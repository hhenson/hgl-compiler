//! GEN-44 and OPS-12: the order predicate on candidates of the four
//! ordering operators. It uses the operands' types and the visible
//! declarations of compare_, independently of which comparison is called.

use super::*;
use crate::body::Slot;
use crate::values::forms::Taken;
use crate::values::requirement_solver::Tested;

/// The active order queries and refusal evidence for one typing read.
#[derive(Default)]
pub(in crate::values) struct OrderTests {
    active: Vec<OrderTest>,
    refusals: Vec<([Location; 2], OrderRefusal)>,
    counted_repeat: Option<[Type; 2]>,
    requirement_base: usize,
    guard_repeats: Vec<([Type; 2], Location, usize)>,
    requirement_verdicts: Vec<(Vec<(Location, Tested)>, bool)>,
}

impl OrderTests {
    /// Record only requirements evaluated during an order query.
    pub(in crate::values) fn traces_requirements(&self) -> bool {
        !self.active.is_empty()
    }

    /// GEN-47: whether this requirement has reached its order test.
    pub(super) fn testing_order(&self, depth: usize) -> bool {
        self.active
            .iter()
            .any(|test| test.requirement_mark == depth)
    }

    /// Keep a definite requirement verdict before any enclosing negation.
    pub(in crate::values) fn record_requirement(
        &mut self,
        path: Option<Vec<(Location, Tested)>>,
        verdict: Option<bool>,
    ) {
        if let (Some(path), Some(verdict)) = (path, verdict) {
            self.requirement_verdicts.push((
                path.into_iter().skip(self.requirement_base).collect(),
                verdict,
            ));
        }
    }

    /// The order diagnostic evidence at the start of a tentative reading.
    pub(in crate::values) fn mark(&self) -> usize {
        self.refusals.len()
    }

    /// Remove diagnostic evidence from a reading that was taken back.
    pub(in crate::values) fn restore(&mut self, mark: usize) {
        self.refusals.truncate(mark);
    }
}

struct OrderTest {
    operands: [Type; 2],
    requirement_mark: usize,
    guard: Option<Location>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct OrderRefusal {
    candidate: Location,
    condition: Option<Location>,
}

struct Comparison<'a> {
    owner: (usize, usize),
    declared: &'a Signature,
    taken: TakenCandidate<'a>,
    condition: Option<SourceUse>,
    unordered: bool,
}

impl<'a> Typer<'a> {
    /// GEN-44a: apply the order predicate after the other A6 conditions.
    pub(super) fn order_holds(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Option<bool> {
        let program = self.env.program;
        let operator = reading.operator;
        if Some(operator.module) != program.core()
            || !matches!(
                reading.operator_declaration.name.as_str(),
                "lt_" | "le_" | "gt_" | "ge_"
            )
        {
            return Some(true);
        }
        let operands: Vec<_> = reading
            .public
            .positional_parameters()
            .take(2)
            .filter_map(|(index, _)| {
                let slot = reading
                    .public
                    .candidate_parameters(tried.signature)
                    .nth(index)??;
                let given = given_for(&tried.given, &tried.bound, slot)?;
                let expected = &taken.signature.parameters[slot].ty;
                let ty = self.order_operand(given, expected, reading.options.requirement_probe);
                Some((given.value.at, ty))
            })
            .collect();
        let [(left, left_ty), (right, right_ty)] = operands.as_slice() else {
            return Some(true);
        };
        let symbolic = names_parameter(left_ty) || names_parameter(right_ty);
        let types = if symbolic {
            let memberships = self.finite_domains().memberships();
            let bindings: Vec<_> = memberships
                .iter()
                .filter_map(|(at, choices)| {
                    let [only] = choices.as_slice() else {
                        return None;
                    };
                    Some((*at, only))
                })
                .collect();
            [
                substitute_within(left_ty, &bindings),
                substitute_within(right_ty, &bindings),
            ]
        } else {
            [left_ty.clone(), right_ty.clone()]
        };
        if types.iter().any(|ty| !whole(ty) || names_parameter(ty)) {
            return Some(true);
        }
        let refused = self.order_with_replay(types, [*left, *right])?;
        if refused.is_empty() {
            return Some(true);
        }
        if let Some(refused_candidates) = reading.options.refused {
            refused_candidates
                .borrow_mut()
                .insert((tried.module, tried.declaration));
        }
        if !symbolic && !reading.options.requirement_probe {
            self.order_tests.refusals.extend(
                refused
                    .into_iter()
                    .map(|refusal| ([*left, *right], refusal)),
            );
        }
        Some(false)
    }

    /// The type before widening, upcasting, wrapping or wiring (GEN-44a.1).
    fn order_operand(&self, given: &Given, expected: &Type, requirement: bool) -> Type {
        let expected_plain = crate::held_type(self.env.program, expected);
        let own = given
            .spelled
            .as_ref()
            .or(given.alone.as_ref())
            .filter(|ty| whole(ty))
            .unwrap_or_else(|| given.ty());
        let own = if requirement {
            crate::held_type(self.env.program, own)
        } else {
            let written = given.node.as_ref().map(SourceUse::view);
            self.written_order_type(&given.value, written, own, expected)
        };
        if requirement {
            return own;
        }
        match (self.taken(&expected_plain, &own), &own) {
            (Some(Taken::Read), Type::Nullable(payload))
            | (Some(Taken::Value), Type::Result { value: payload, .. }) => *payload.clone(),
            (Some(Taken::ValueRead), Type::Result { value, .. }) => match value.as_ref() {
                Type::Nullable(payload) => *payload.clone(),
                _ => own,
            },
            (Some(Taken::Nullable), Type::Result { value, .. }) => Type::Nullable(value.clone()),
            _ => own,
        }
    }

    /// GEN-44a.1: read the types the entries give before the enclosing
    /// aggregate's candidate can widen them.
    fn written_order_type(
        &self,
        value: &Expr,
        written: Option<crate::values::Written<'_>>,
        own: &Type,
        expected: &Type,
    ) -> Type {
        let written = written.map(crate::values::Written::ungrouped);
        if written.is_some_and(|node| {
            exact::writes_member(node)
                || matches!(
                    node.term(),
                    Term::Atom(Literal::Integer(_) | Literal::Float(_))
                )
                || matches!(node.term(), Term::Apply { .. }) && is_integer_literal(value)
        }) {
            return crate::held_type(self.env.program, expected);
        }
        if let ExprKind::Widen(inner) = &value.kind {
            return self.written_order_type(inner, written, &inner.ty, expected);
        }
        let mut entries = written
            .filter(|node| node.aggregate().is_some())
            .into_iter()
            .flat_map(crate::values::Written::entries);
        let item_type = |value: &Expr, written, expected: &Type| {
            self.written_order_type(value, written, &value.ty, expected)
        };
        match (&value.kind, expected) {
            (ExprKind::Tuple(items), Type::Tuple(places)) if items.len() == places.len() => {
                Type::Tuple(
                    items
                        .iter()
                        .zip(places)
                        .map(|(item, place)| item_type(item, entries.next(), place))
                        .collect(),
                )
            }
            (ExprKind::Sequence(items), Type::List { element, size }) => {
                let element = self.order_collection_part(
                    items
                        .iter()
                        .map(|item| item_type(item, entries.next(), element)),
                    element,
                );
                let size = match own {
                    Type::List { size, .. } => size.clone(),
                    _ => size.clone(),
                };
                Type::List {
                    element: Box::new(element),
                    size,
                }
            }
            (ExprKind::Sequence(items), Type::Set(element)) => Type::Set(Box::new(
                self.order_collection_part(
                    items
                        .iter()
                        .map(|item| item_type(item, entries.next(), element)),
                    element,
                ),
            )),
            (ExprKind::Pairs(_) | ExprKind::Sequence(_), Type::Dict { key, value: place }) => {
                let mut pairs = entries.filter(|entry| entry.direct() && entry.pair());
                let types: Vec<_> = hir::dictionary_entries(value)
                    .map(|(k, v)| {
                        let pair = pairs.next();
                        (
                            item_type(k, pair.and_then(|pair| pair.operand(Operand::Key)), key),
                            item_type(v, pair.and_then(|pair| pair.operand(Operand::Value)), place),
                        )
                    })
                    .collect();
                Type::Dict {
                    key: Box::new(
                        self.order_collection_part(types.iter().map(|(key, _)| key.clone()), key),
                    ),
                    value: Box::new(
                        self.order_collection_part(
                            types.into_iter().map(|(_, value)| value),
                            place,
                        ),
                    ),
                }
            }
            (ExprKind::Construct { .. }, _) if whole(&value.ty) => {
                crate::held_type(self.env.program, &value.ty)
            }
            _ if whole(own) => crate::held_type(self.env.program, own),
            _ => crate::held_type(self.env.program, expected),
        }
    }

    /// Keep a type shared by the entries where they have one.
    fn order_collection_part(
        &self,
        mut types: impl Iterator<Item = Type>,
        expected: &Type,
    ) -> Type {
        let Some(first) = types.next() else {
            return crate::held_type(self.env.program, expected);
        };
        types
            .try_fold(first, |earlier, later| {
                if self.admits(&earlier, &later) {
                    Some(earlier)
                } else if self.admits(&later, &earlier) {
                    Some(later)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| crate::held_type(self.env.program, expected))
    }

    /// GEN-47.2: replay a guard-dependent repeat with the order counted.
    fn order_with_replay(
        &mut self,
        operands: [Type; 2],
        at: [Location; 2],
    ) -> Option<Vec<OrderRefusal>> {
        let outer = self.order_tests.active.is_empty();
        if outer {
            self.order_tests.requirement_base = self.solver.order_test_mark();
        }
        let verdict = self.compare_order(operands.clone(), at);
        if !outer {
            return verdict;
        }
        let repeats = std::mem::take(&mut self.order_tests.guard_repeats);
        let original_requirements = std::mem::take(&mut self.order_tests.requirement_verdicts);
        for (repeat, guard, depth) in repeats {
            let mark = self.mark();
            self.order_tests.counted_repeat = Some(repeat);
            let counted = self.independent_selection(|typer| {
                typer.order_tests.requirement_base = typer.solver.order_test_mark();
                typer.compare_order(operands.clone(), at)
            });
            self.order_tests.counted_repeat = None;
            let replayed_requirements = std::mem::take(&mut self.order_tests.requirement_verdicts);
            self.take_back(mark, false);
            let loses_requirement = original_requirements.iter().any(|(path, held)| {
                *held
                    && path.len() >= depth
                    && replayed_requirements
                        .iter()
                        .any(|(other, held)| !*held && other == path)
            });
            if let (Some(left_out), Some(counted)) = (&verdict, counted)
                && left_out.is_empty() != counted.is_empty()
                && (left_out.is_empty() || loses_requirement)
            {
                let primary = self.solver.root().unwrap_or(at[0]);
                self.solver.count_cycle(true);
                self.results.diagnostics.emit(
                    error(
                        Category::Constraint,
                        codes::REQUIRES_CYCLE,
                        primary,
                        "counting the repeated order changes whether these operands have an order"
                            .to_owned(),
                        "GEN-16, GEN-47",
                    )
                    .with_related(
                        guard,
                        "this comparison candidate requires the order under test",
                    ),
                );
                return None;
            }
        }
        verdict
    }

    /// GEN-44a.2–3 and GEN-48: match both phases on the plain parameter
    /// forms, then use only comparisons left by R5 and R6.
    fn compare_order(
        &mut self,
        operands: [Type; 2],
        at: [Location; 2],
    ) -> Option<Vec<OrderRefusal>> {
        let program = self.env.program;
        let Some(operator) = self.selection.identity(program, "compare_") else {
            return Some(Vec::new());
        };
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(Vec::new());
        };
        let candidates = self.requirement_candidates(operator, true);
        let descriptor = |module: usize, declaration: usize| {
            let owner = program.modules[module].declarations[declaration].owner?;
            Some(&program.body_tree.owner(owner).declaration)
        };
        if !candidates.iter().any(|&(module, declaration, _)| {
            descriptor(module, declaration).is_some_and(|body| !body.order_statements.is_empty())
        }) {
            return Some(Vec::new());
        }
        // GEN-47: a positive repeat through order conditions alone holds.
        // The requirement solver continues to handle repeated requires calls.
        if let Some(repeat) = self
            .order_tests
            .active
            .iter()
            .position(|test| test.operands == operands)
        {
            let mark = self.order_tests.active[repeat].requirement_mark;
            if self.solver.negated_since_order_test(mark) {
                let primary = self.solver.root().unwrap_or(at[0]);
                self.solver.count_cycle(false);
                if !super::super::requirements::cycle_reported(self.results.diagnostics, primary) {
                    self.results.diagnostics.emit(error(
                        Category::Constraint,
                        codes::REQUIRES_CYCLE,
                        primary,
                        "the order test returns to the same operand types through a negated requirement".to_owned(),
                        "GEN-16, GEN-47",
                    ));
                }
                return None;
            }
            // A comparison guard asking for this same order cannot use
            // the order it is still establishing (GEN-47.2).
            let guard = self.order_tests.active[repeat..]
                .iter()
                .find_map(|test| test.guard);
            if self.order_tests.counted_repeat.as_ref() == Some(&operands) {
                return Some(Vec::new());
            }
            if self.order_tests.counted_repeat.is_none()
                && let Some(guard) = guard
                && !self
                    .order_tests
                    .guard_repeats
                    .iter()
                    .any(|(seen, _, _)| seen == &operands)
            {
                self.order_tests.guard_repeats.push((
                    operands,
                    guard,
                    mark.saturating_sub(self.order_tests.requirement_base),
                ));
            }
            return Some(
                guard
                    .map(|candidate| OrderRefusal {
                        candidate,
                        condition: None,
                    })
                    .into_iter()
                    .collect(),
            );
        }
        if self.order_tests.active.len() >= crate::instance_set::NESTING {
            return None;
        }
        let given: Vec<_> = operands
            .iter()
            .zip(at)
            .enumerate()
            .map(|(slot, (ty, at))| {
                Given::witness(
                    Key::Position(slot),
                    Expr {
                        ty: ty.clone(),
                        kind: ExprKind::Unread,
                        at,
                        category: ValueCategory::Unsettled,
                        widened: false,
                    },
                )
            })
            .collect();
        let signatures: Vec<_> = candidates
            .iter()
            .map(|&(_, _, signature)| {
                let mut plain = signature.clone();
                for parameter in &mut plain.parameters {
                    parameter.ty = crate::held_type(program, &parameter.ty);
                }
                plain
            })
            .collect();
        let mut admitted = Vec::new();
        self.order_tests.active.push(OrderTest {
            operands,
            requirement_mark: self.solver.order_test_mark(),
            guard: None,
        });
        for (&(module, declaration, _), signature) in candidates.iter().zip(&signatures) {
            let part = &program.modules[module].declarations[declaration];
            let taken = self.order_candidate(
                ((module, declaration), part),
                (operator, public),
                signature,
                &given,
            );
            let Some(taken) = taken else {
                continue;
            };
            let unordered = descriptor(module, declaration)
                .is_some_and(|body| !body.order_statements.is_empty());
            let condition = part.source_root(program, Slot::OrderCondition);
            admitted.push(Comparison {
                owner: (module, declaration),
                declared: signature,
                taken,
                condition,
                unordered,
            });
        }
        let mut refusals = Vec::new();
        let mut untold = false;
        for candidate in &admitted {
            if !candidate.unordered
                || admitted.iter().any(|other| {
                    if candidate.owner == other.owner {
                        return false;
                    }
                    let exactness =
                        self.order_exactness(public, &given, &other.taken, &candidate.taken);
                    exactness == Specific::More
                        || exactness == Specific::Same
                            && selection::outranks(
                                (
                                    other.declared,
                                    &other.taken.signature,
                                    &other.taken.type_packs,
                                ),
                                (
                                    candidate.declared,
                                    &candidate.taken.signature,
                                    &candidate.taken.type_packs,
                                ),
                                public,
                                &|supplied, left, right| {
                                    parent_order(program, supplied, left, right)
                                },
                                |left, right| {
                                    let left = other
                                        .declared
                                        .positional_parameters()
                                        .position(|(slot, _)| slot == left)?;
                                    let right = candidate
                                        .declared
                                        .positional_parameters()
                                        .position(|(slot, _)| slot == right)?;
                                    let argument = given.get(left)?;
                                    if left != right {
                                        return None;
                                    }
                                    selection::Supplied::of(std::iter::once((
                                        argument.ty(),
                                        &argument.value,
                                    )))
                                },
                            )
                })
            {
                continue;
            }
            let arguments = (
                &candidate.taken.generics[..],
                &candidate.taken.type_packs[..],
            );
            if let Some(condition) = &candidate.condition {
                match self.comparison_condition(candidate.owner, arguments, Some(condition)) {
                    Some(true) => continue,
                    Some(false) => {}
                    None => {
                        untold = true;
                        continue;
                    }
                }
            }
            let declaration = &program.modules[candidate.owner.0].declarations[candidate.owner.1];
            refusals.push(OrderRefusal {
                candidate: declaration.at,
                condition: candidate
                    .condition
                    .as_ref()
                    .map(|condition| condition.condition_term().at()),
            });
        }
        self.order_tests.active.pop();
        (!untold || !refusals.is_empty()).then_some(refusals)
    }

    /// GEN-44a.2 applies R5 to type-only operands, with neither lifting nor widening.
    fn order_exactness(
        &self,
        public: &Signature,
        given: &[Given],
        left: &TakenCandidate<'_>,
        right: &TakenCandidate<'_>,
    ) -> Specific {
        let left_places = bound(&left.signature, public, given, None);
        let right_places = bound(&right.signature, public, given, None);
        let widenings = |taken: &TakenCandidate<'_>, place, given| {
            argument_place_type(&taken.signature, &taken.type_packs, place)
                .and_then(|ty| self.argument_widening(given, ty, false))
        };
        match (left_places, right_places) {
            (Some(left_places), Some(right_places)) => {
                given.iter().zip(left_places).zip(right_places).fold(
                    Specific::Same,
                    |order, ((given, left_place), right_place)| {
                        order.and(exact::widening_order(
                            widenings(left, left_place, given),
                            widenings(right, right_place, given),
                        ))
                    },
                )
            }
            _ => Specific::Same,
        }
    }

    /// GEN-44a.2: bind a compare_ declaration as a type-only, optionless
    /// requirement, without any implicit operand conversions.
    fn order_candidate<'s>(
        &mut self,
        (owner, part): ((usize, usize), &Declaration),
        (operator, public): (OperatorRef, &Signature),
        signature: &'s Signature,
        given: &[Given],
    ) -> Option<TakenCandidate<'s>> {
        let bound = bound(signature, public, given, None)?;
        let wanted = Wanted {
            named_spread: None,
            place: None,
            among: None,
            explicit_result: false,
            lifted: None,
            said: None,
            callback: None,
        };
        let defaults = |generic: &GenericParameter, _: &[Option<Argument>]| {
            self.default_constant(part, generic)
                .map(|default| (default, false))
        };
        let taken = instance(
            self,
            signature,
            (owner.0, part),
            (given, &bound),
            (&wanted, None),
            (&|_, _| false, &defaults, None),
            &mut |_| ResultBinding::Whole,
        )?;
        if !self
            .fits_call(
                (owner.0, part, signature, &taken.signature),
                (operator, public),
                &taken.type_packs,
                (given, &bound, &wanted),
                (false, false, true),
                None,
            )
            .ok()?
        {
            return None;
        }
        if self
            .public_requirement_holds(
                (operator, &[]),
                public,
                (&taken.signature, (&taken.type_packs, &bound)),
                &wanted,
                given,
            )
            .0
            != Some(true)
        {
            return None;
        }
        if part.requirement(self.env.program).is_some() {
            let active = self.order_tests.active.len() - 1;
            self.order_tests.active[active].guard = Some(part.at);
            let holds =
                self.comparison_condition(owner, (&taken.generics, &taken.type_packs), None);
            self.order_tests.active[active].guard = None;
            if holds != Some(true) {
                return None;
            }
        }
        Some(taken)
    }

    /// GEN-44b and GEN-46: report the declarations that ruled out ordering.
    pub(in crate::values) fn unordered_comparison(
        &self,
        name: &str,
        at: Location,
        given: &[Given],
    ) -> Option<Diagnostic> {
        if !matches!(
            name,
            "<" | "<=" | ">" | ">=" | "lt_" | "le_" | "gt_" | "ge_"
        ) {
            return None;
        }
        let mut refusals = self
            .order_tests
            .refusals
            .iter()
            .filter(|(locations, _)| {
                locations
                    .iter()
                    .all(|at| given.iter().any(|arg| arg.value.at == *at))
            })
            .map(|(_, refusal)| refusal);
        let first = refusals.next()?;
        let mut reported = HashSet::new();
        let mut report = error(
            Category::Operator,
            codes::OPERATOR_UNORDERED,
            at,
            format!("`{name}` requires ordered operands"),
            "GEN-44, GEN-46",
        );
        for refusal in std::iter::once(first).chain(refusals) {
            if reported.insert(refusal.candidate) {
                report = report
                    .with_related(refusal.candidate, "this `compare_` candidate has no order");
                if let Some(condition) = refusal.condition {
                    report = report.with_related(condition, "this order requirement does not hold");
                }
            }
        }
        Some(report)
    }
}
