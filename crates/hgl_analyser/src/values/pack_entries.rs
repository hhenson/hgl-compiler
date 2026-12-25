//! The entries of a pack that a call passes on, read one by one in an
//! instance (FN-19): a call's spreads expanded into typed arguments, and
//! each entry read or borrowed. `arguments` and `operators` place them.

use super::Typer;
use super::read_state::BoundPack;
use crate::body::Term;
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::terms::{CoreName, Head, Operand, Predicate};
use crate::constant::{Fault, Scope};
use crate::hir::{Expr, ExprKind, LocalId, PackKey, TypePackArgument, ValueCategory};
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Scalar, Type};
use crate::values::SourceUse;
use crate::values::operands::ungrouped;
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};

/// The temporal input behind a forwarded entry, carried from the spread's
/// loop so a read or a borrow needs no search of the inputs (TYPE-9).
#[derive(Clone)]
pub(super) struct ForwardedInput {
    /// The node's input pack parameter.
    pub(super) pack: LocalId,
    /// The entry's input type before a hook projects it to its payload.
    pub(super) raw: Type,
}

/// The operand of each spread, in the order it is written.
pub(super) fn spread_operands(list: &SourceUse) -> impl Iterator<Item = SourceUse> + '_ {
    list.spreads()
}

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

impl<'a> Typer<'a> {
    /// FN-19, TIME-4, TYPE-9: an ordinary parameter reads a forwarded
    /// entry's matched payload, all valid as the input's own type needs,
    /// with the same lifecycle and guard checks as an index of it.
    pub(super) fn read_forwarded_entry(
        &mut self,
        input: &ForwardedInput,
        key: &PackKey,
        entry: &Expr,
        source: &SourceUse,
    ) {
        let whole = super::children::read_whole_all_valid(&input.raw);
        self.pack_input_read(input.pack, Some(key.clone()), source.view(), whole);
        self.signal_read(input.pack, entry.at, Some((&entry.ty, source.text())));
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

    /// Whether a written computed spread must wait for its own keys.
    pub(super) fn deferred_computed_spread(&self, list: &SourceUse) -> bool {
        spread_operands(list).map(ungrouped).any(|spread| {
            if spread.pack_comprehension() {
                !self.computed_spread_ready(&spread)
            } else {
                self.source_local(&spread).is_some_and(|local| {
                    matches!(
                        self.flow.bound_packs().get(&self.pack_origin(local)),
                        Some(BoundPack::Deferred)
                    )
                })
            }
        })
    }

    /// Keep the whole spread unread when the constant reader cannot yet
    /// choose a branch. A known type error is reported by the pass itself.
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
            matches!(
                self.selected_pack_entry(entry.ungrouped(), (binding, &argument)),
                Ok(_) | Err((_, Fault::Mismatch(_) | Fault::NoMember(_) | Fault::NoEnum))
            )
        })
    }

    /// Find the selected expression of an `if` chain, or omit this key.
    fn selected_pack_entry(
        &self,
        mut entry: SourceUse,
        key: (Location, &Argument),
    ) -> Result<Option<SourceUse>, (SourceUse, Fault)> {
        while entry.conditional() {
            let (Some(condition), Some(then)) = (entry.guard(), entry.branch(true)) else {
                return Ok(None);
            };
            if self
                .pack_condition(&condition, key)
                .map_err(|fault| (condition, fault))?
            {
                return Ok(Some(then));
            }
            let Some(otherwise) = entry.branch(false) else {
                return Ok(None);
            };
            entry = ungrouped(otherwise);
        }
        Ok(Some(entry))
    }

    fn pack_condition(
        &self,
        condition: &SourceUse,
        key: (Location, &Argument),
    ) -> Result<bool, Fault> {
        self.read_pack_condition(condition, Some(key))
    }

    /// The value of a comprehension's condition in one pass of its pack (FN-19).
    pub(super) fn read_pack_condition(
        &self,
        condition: &SourceUse,
        key: Option<(Location, &Argument)>,
    ) -> Result<bool, Fault> {
        let expected = Type::Scalar(Scalar::Bool);
        match self.pack_pass_constant(condition, &expected, key)? {
            ConstantValue::Bool(value) => Ok(value),
            _ => Err(Fault::NotConstant),
        }
    }

    /// CTRL-16, EXPR-34: what an `if` on `condition` selects where that is "a
    /// constant expression that holds a test of a type", and `None` where it
    /// is not one. The answer is not known where the condition names a
    /// generic parameter, or a type that has been reported: each instance
    /// then selects the branch (GEN-7j, condition 2).
    pub(super) fn type_condition(&self, condition: &SourceUse) -> Option<Option<bool>> {
        self.holds_type_test(condition)
            .then(|| self.constant_condition(condition))?
            .and_then(|read| match read {
                Folded::Holds(holds) => Some(Some(holds)),
                Folded::InInstance => Some(None),
                // It selects none, and fails where it is evaluated.
                Folded::Fails => None,
            })
    }

    /// EXPR-34: "Where the left side names a type, the test is GEN-3e's
    /// `T is S`". The written-type pass has recorded what names one.
    pub(super) fn tests_type(&self, node: &SourceUse) -> bool {
        node.predicate() == Some(Predicate::Is)
            && node.operand(Operand::Left).is_some_and(|left| {
                super::tables::names_type(self.env.program, left.owner, left.used)
                    && !self.gives_value(&left)
            })
    }

    /// GEN-13a, condition 4: a parameter whose kind nothing determines is
    /// what the call supplies: a value, in `free<3>()`.
    fn gives_value(&self, left: &SourceUse) -> bool {
        let written = self.env.program.written_of(left.owner, left.used);
        let Some(Type::Parameter { at, .. }) = written.map(|written| &written.ty) else {
            return false;
        };
        let given = self.env.instance().iter().find(|(own, _)| own == at);
        matches!(given, Some((_, Argument::Constant(_))))
    }

    /// EXPR-34, condition 7: "S is a type". Reports the right side of a test
    /// where the call has made it a value.
    pub(super) fn reject_given_value(&mut self, side: &SourceUse) -> bool {
        let value = self.gives_value(side);
        if value {
            self.results.diagnostics.emit(crate::error(
                hgl_diagnostics::Category::Type,
                crate::codes::TYPE_NOT_A_TYPE,
                side.at(),
                "this is given a value, and a test takes a type here".to_string(),
                "EXPR-34",
            ));
        }
        value
    }

    /// EXPR-34: resolves the two types that the test `node` compares in this
    /// reading, for [`Typer::constant_condition`].
    pub(super) fn resolve_tested_types(&mut self, node: &SourceUse) {
        for side in [Operand::Left, Operand::Right] {
            let Some(side) = node.operand(side) else {
                continue;
            };
            if self.reject_given_value(&side) {
                continue;
            }
            if let Some(ty) = self.written_type_at(side.owner, side.used) {
                let ty = self.project_pack_pass_type(&ty, side.at());
                let key = self.env.tree().annotation_key(side.owner, side.used);
                self.tested_types.insert(key, ty);
            }
        }
    }

    pub(super) fn holds_type_test(&self, condition: &SourceUse) -> bool {
        condition.operations().any(|part| self.tests_type(&part))
    }

    /// The value of a condition that is a constant expression, by its parts.
    fn constant_condition(&self, condition: &SourceUse) -> Option<Folded> {
        let condition = condition.ungrouped();
        if self.tests_type(&condition) {
            let (left, right) = condition.predicate_pair()?;
            let ty = |side: &SourceUse| {
                let key = self.env.tree().annotation_key(side.owner, side.used);
                (self.tested_types.get(&key))
                    .or_else(|| self.env.written_at(key))
                    .filter(|ty| closed(ty))
            };
            let holds = ty(&left).zip(ty(&right)).and_then(|(tested, parent)| {
                super::fit::is_or_inherits(self.env.program, tested, parent)
            });
            return Some(holds.map_or(Folded::InInstance, Folded::Holds));
        }
        if condition.predicate() == Some(Predicate::Membership) {
            let holds = self.read_pack_condition(&condition, None);
            return Some(holds.map_or(Folded::InInstance, Folded::Holds));
        }
        if let Term::Apply {
            head: Head::Identity(CoreName::Unary(UnaryOperator::Not)),
            ..
        } = condition.term()
            && !condition.configured()
        {
            let read = self.constant_condition(&condition.operand(Operand::Sole)?)?;
            return Some(match read {
                Folded::Holds(holds) => Folded::Holds(!holds),
                read => read,
            });
        }
        if let Term::Apply {
            head: Head::Identity(CoreName::Binary(operator)),
            ..
        } = condition.term()
            && !condition.configured()
        {
            let of_tests = match operator {
                BinaryOperator::And | BinaryOperator::Or => true,
                BinaryOperator::Equal | BinaryOperator::NotEqual => {
                    self.holds_type_test(&condition)
                }
                _ => false,
            };
            if of_tests {
                let left = self.constant_condition(&condition.operand(Operand::Left)?)?;
                let right = self.constant_condition(&condition.operand(Operand::Right)?)?;
                // EXPR-6: "the right operand is evaluated only where the
                // left does not decide". One that fails there says nothing.
                let decides = match operator {
                    BinaryOperator::And => Some(Folded::Holds(false)),
                    BinaryOperator::Or => Some(Folded::Holds(true)),
                    _ => None,
                };
                return Some(match (left, right) {
                    // CTRL-16: a condition that names a generic parameter
                    // selects in each instance, whatever the left decides.
                    (_, Folded::InInstance) => Folded::InInstance,
                    (left, _) if Some(left) == decides => left,
                    (Folded::Holds(left), Folded::Holds(right)) => Folded::Holds(match operator {
                        BinaryOperator::And | BinaryOperator::Or => right,
                        BinaryOperator::Equal => left == right,
                        _ => left != right,
                    }),
                    (Folded::Holds(_), right) => right,
                    (left, _) => left,
                });
            }
        }
        let expected = Type::Scalar(Scalar::Bool);
        let read = self
            .pack_pass_constant(&condition, &expected, None)
            .or_else(|_| self.source_constant(&condition, Some(&expected)));
        match read {
            Ok(ConstantValue::Bool(value)) => Some(Folded::Holds(value)),
            Ok(value) => (self.left_to_instances(&value)).then_some(Folded::InInstance),
            Err(Fault::Failed) => Some(Folded::Fails),
            Err(_) => None,
        }
        .or_else(|| {
            let typed = self.typed_value(condition.view(), Some(&expected)).ok()?;
            typed.evaluation_failed().then_some(Folded::Fails)
        })
    }

    /// A constant read in one pass over a pack, with the key the pass binds
    /// (FN-19).
    pub(super) fn pack_pass_constant(
        &self,
        node: &SourceUse,
        expected: &Type,
        key: Option<(Location, &Argument)>,
    ) -> Result<ConstantValue, Fault> {
        let inputs = self.env.inputs.pack_inputs.ok_or(Fault::NotConstant)?;
        let arguments: Vec<_> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .map(|(at, value)| (*at, value))
            .chain(key)
            .collect();
        let parameter = |at| {
            let generic = self
                .env
                .signature
                .generics
                .iter()
                .find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            }
        };
        let scope = Scope {
            program: self.env.program,
            file: self.env.file,
            parameter: &parameter,
            arguments: &arguments,
            type_packs: inputs.types.bindings(),
            constants: &self.constants,
        };
        let read = crate::constant::typed((node.owner, node.used), Some(expected), &scope)?;
        crate::constant::fit(read, Some(expected), self.env.program)
    }

    /// The owning parameter or comprehension, through any `let` binding.
    pub(super) fn pack_origin(&self, local: LocalId) -> LocalId {
        match self.flow.bound_packs().get(&local) {
            Some(BoundPack::Alias(origin)) => *origin,
            _ => local,
        }
    }

    /// A concrete membership condition selects this arm's source reports.
    pub(super) fn report_pack_branch(&mut self, branch: &SourceUse) {
        let file = self.env.file;
        self.results.record_pack_branches(
            std::iter::successors(Some(branch.clone()), SourceUse::parent).filter_map(|arm| {
                let parent = arm.parent()?;
                (super::tables::selects_branch(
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
            let Some(local) = self.source_local(&operand) else {
                continue;
            };
            let local = self.pack_origin(local);
            if let Some(BoundPack::Entries(entries)) = self.flow.bound_packs().get(&local) {
                let at = source.at();
                forwarded.extend(entries.iter().map(|(key, entry)| ForwardedArgument {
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
            // FN-20: a node's condition spreads an input pack as a hook
            // does, and reads each entry's payload (FN-12, TYPE-11).
            let condition = self.node_condition() && self.is_temporal_input(local);
            let temporal = (condition
                || (self.modes.hook().is_some() && self.is_temporal_input(local)))
            .then_some(local);
            for input in inputs
                .values
                .iter()
                .filter(|input| input.parameter == local)
            {
                let key = input.key.clone();
                // FN-12, FN-19: a hook reads each entry of an input pack
                // it spreads as its payload, as an index of it does
                // (TYPE-9, TYPE-11).
                let ty = if temporal.is_some() {
                    super::held::held_type(self.env.program, input.ty.omission_removed())
                } else {
                    input.ty.clone()
                };
                let carried = temporal.map(|pack| ForwardedInput {
                    pack,
                    raw: input.ty.clone(),
                });
                let value = Expr {
                    kind: ExprKind::PackEntry {
                        pack: local,
                        key: key.clone(),
                    },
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
        for key in pack.keys.iter().cloned() {
            let Some(argument) = pack_key_argument(&key) else {
                continue;
            };
            match self.selected_pack_entry(entry.ungrouped(), (key_binding, &argument)) {
                Ok(Some(source)) => {
                    let outer = self.flow.enter_pack_pass(
                        (key_binding, argument),
                        name.text.as_ref().to_string(),
                        key.clone(),
                    );
                    self.report_pack_branch(&source);
                    let value = self.read_source(&source, None);
                    forwarded.push(ForwardedArgument {
                        key,
                        input: None,
                        source,
                        value,
                    });
                    self.flow.leave_pack_pass(outer);
                }
                Ok(None) => {}
                Err((condition, _)) => self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    condition.at(),
                    "a pack loop condition must be a constant bool".to_string(),
                    "FN-19",
                )),
            }
        }
    }

    /// GEN-17: an annotation in a computed pass sees its key's concrete
    /// type, which was still unknown when the function body was entered.
    pub(super) fn project_pack_pass_type(&mut self, ty: &Type, at: Location) -> Type {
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

/// What a condition that is a constant expression comes to (CTRL-16).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Folded {
    /// It holds, or does not.
    Holds(bool),
    /// It names a generic parameter, or a type that has been reported.
    InInstance,
    /// Its evaluation fails (UNIT-13).
    Fails,
}

/// Whether an instance has nothing more to say of `ty`: it names no generic
/// parameter and no member of a pack, and it is known.
fn closed(ty: &Type) -> bool {
    !ty.any_part(
        &|part| {
            matches!(
                part,
                Type::Parameter { .. }
                    | Type::PackMember { .. }
                    | Type::StripNull(_)
                    | Type::Expansion { .. }
                    | Type::Unknown
            )
        },
        &|constant| constant.value.key().is_none(),
    )
}
