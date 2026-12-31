//! GEN-44 and OPS-12: the order predicate on candidates of the four
//! ordering operators. It uses the operands' types and the visible
//! declarations of compare_, independently of which comparison is called.

use super::*;
use crate::body::Slot;
use crate::values::forms::Taken;

/// The active order queries and refusal evidence for one typing read.
#[derive(Default)]
pub(in crate::values) struct OrderTests {
    active: Vec<OrderTest>,
    refusals: Vec<([Location; 2], OrderRefusal)>,
}

impl OrderTests {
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
    ) -> bool {
        let program = self.env.program;
        let operator = reading.operator;
        if Some(operator.module) != program.core()
            || !matches!(
                reading.operator_declaration.name.as_str(),
                "lt_" | "le_" | "gt_" | "ge_"
            )
        {
            return true;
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
            return true;
        };
        if !whole(left_ty)
            || !whole(right_ty)
            || names_parameter(left_ty)
            || names_parameter(right_ty)
        {
            return true;
        }
        let refused = self.compare_order([left_ty.clone(), right_ty.clone()], [*left, *right]);
        if refused.is_empty() {
            return true;
        }
        if let Some(refused_candidates) = reading.options.refused {
            refused_candidates
                .borrow_mut()
                .insert((tried.module, tried.declaration));
        }
        if !reading.options.requirement_probe {
            self.order_tests.refusals.extend(
                refused
                    .into_iter()
                    .map(|refusal| ([*left, *right], refusal)),
            );
        }
        false
    }

    /// The type before widening, upcasting, wrapping or wiring (GEN-44a.1).
    fn order_operand(&self, given: &Given, expected: &Type, requirement: bool) -> Type {
        let expected_plain = plain_order_type(expected);
        let own = given
            .spelled
            .as_ref()
            .or(given.alone.as_ref())
            .filter(|ty| whole(ty))
            .unwrap_or_else(|| given.ty());
        let own = if whole(own) && (requirement || !is_integer_literal(&given.value)) {
            plain_order_type(own)
        } else {
            expected_plain.clone()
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

    /// GEN-44a.2–3 and GEN-48: match both phases on the plain parameter
    /// forms, then use only comparisons left by R5 and R6.
    fn compare_order(&mut self, operands: [Type; 2], at: [Location; 2]) -> Vec<OrderRefusal> {
        let program = self.env.program;
        let Some(operator) = self.selection.identity(program, "compare_") else {
            return Vec::new();
        };
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Vec::new();
        };
        let candidates = self.requirement_candidates(operator, true);
        let descriptor = |module: usize, declaration: usize| {
            let owner = program.modules[module].declarations[declaration].owner?;
            Some(&program.body_tree.owner(owner).declaration)
        };
        if !candidates.iter().any(|&(module, declaration, _)| {
            descriptor(module, declaration).is_some_and(|body| !body.order_statements.is_empty())
        }) {
            return Vec::new();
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
                return Vec::new();
            }
            // A comparison guard asking for this same order cannot use
            // the order it is still establishing (GEN-47.2).
            return self.order_tests.active[repeat..]
                .iter()
                .find_map(|test| test.guard)
                .map(|candidate| OrderRefusal {
                    candidate,
                    condition: None,
                })
                .into_iter()
                .collect();
        }
        if self.order_tests.active.len() >= crate::instance_set::NESTING {
            return Vec::new();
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
                    parameter.ty = plain_order_type(&parameter.ty);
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
        for candidate in &admitted {
            if !candidate.unordered
                || admitted.iter().any(|other| {
                    candidate.owner != other.owner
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
                            &|supplied, left, right| parent_order(program, supplied, left, right),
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
            if let Some(condition) = &candidate.condition
                && self.comparison_condition(candidate.owner, arguments, Some(condition))
                    != Some(false)
            {
                continue;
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
        refusals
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

/// GEN-44a: use the value form at the depths traversed by lifting.
fn plain_order_type(ty: &Type) -> Type {
    let plain = |part: &Type| Box::new(plain_order_type(part));
    match ty {
        Type::Atomic(value) => plain_order_type(value),
        Type::RollingWindow { value, .. } => Type::List {
            element: plain(value),
            size: None,
        },
        Type::List { element, size } => Type::List {
            element: plain(element),
            size: size.clone(),
        },
        Type::Tuple(items) => Type::Tuple(items.iter().map(plain_order_type).collect()),
        Type::Dict { key, value } => Type::Dict {
            key: key.clone(),
            value: plain(value),
        },
        Type::Nullable(value) => Type::Nullable(plain(value)),
        Type::Result { value, error } => Type::Result {
            value: plain(value),
            error: error.clone(),
        },
        _ => ty.clone(),
    }
}
