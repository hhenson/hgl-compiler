//! What a condition proves of the bindings and inputs it tests, where it
//! holds and where it does not (ERR-3, ERR-12, TIME-4; layer 8). Part of the
//! typing pass ([`super`]).

use hgl_diagnostics::Location;

use super::{Fact, Typer, children};
use crate::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, LocalId, UnaryOperator, Value, ValueCategory,
};
use crate::program::LocalKind;
use crate::types::Type;

/// The immutable binding a tag or null test reads, and where. An inferred
/// child binding keeps its identity through an endpoint read (ERR-3, ERR-12,
/// ERR-14). [`Typer::proof_binding`] gives the name it proves its fact of.
fn proof_read(value: &Expr) -> Option<(LocalId, Location)> {
    let child = |read: &Expr| match read.kind {
        ExprKind::BoundChild(local) => Some((local, read.at)),
        _ => None,
    };
    match &value.kind {
        ExprKind::BoundChild(_) => child(value),
        ExprKind::CheckedChild {
            read,
            result: false,
            ..
        } => child(read),
        ExprKind::PresentChild(read) | ExprKind::ProvedStruct(read) => proof_read(read),
        _ => value.named_local().map(|local| (local, value.at)),
    }
}

impl<'a> Typer<'a> {
    /// The immutable name that a null, tag or struct test of `value` proves
    /// its fact of. ERR-3, ERR-12: the fact is of the name that was tested,
    /// so a `let` that holds an input and the input each have their own.
    /// That the endpoint is valid is a fact of both (TIME-4).
    pub(super) fn proof_binding(&self, value: &Expr) -> Option<LocalId> {
        let (local, at) = proof_read(value)?;
        Some(self.kept_name(local, at))
    }

    /// An ordinary binding may still be unknown where a generic
    /// graph is read. Keep its null test until this instance is known.
    pub(super) fn deferred_presence(&self, local: LocalId) -> bool {
        self.modes.graph() && self.flow.locals()[local].category != ValueCategory::Connection
    }

    /// The bindings the condition `condition` proves are not null: those
    /// where it holds, and those where it does not.
    ///
    /// ERR-12: "An immutable nullable parameter or local may be tested
    /// directly against null." A `var` may be given a null after its
    /// test, and so is proved nothing of.
    pub(super) fn null_tests_with(
        &self,
        condition: &Expr,
        nullable: impl Fn(&Type) -> bool,
    ) -> (Vec<Fact>, Vec<Fact>) {
        // ERR-12, ERR-3: "An immutable ... binding, a `let`, a
        // parameter, or an iteration binding".
        let immutable = |local: LocalId| {
            matches!(
                self.flow.locals()[local].kind,
                LocalKind::Parameter | LocalKind::Let | LocalKind::Iteration
            )
        };
        let payload = |local: LocalId| match &self.flow.locals()[local].ty {
            Type::Endpoint(payload) if self.flow.holds_child(local) => payload,
            ty => ty,
        };
        // ERR-12, TYPE-9, TYPE-14: in `atomic<V?>?` only the inner
        // question mark describes a nullable value.
        let refinable = |local: LocalId| {
            let ty = payload(local);
            immutable(local)
                && (nullable(ty)
                    || matches!(ty, Type::Unknown | Type::Hole) && self.deferred_presence(local))
        };
        // ERR-3: "In composition a test of a connection is an ordinary
        // lifted call (FN-6): it gives a connection of `bool` and no
        // fact."
        // A binding written `result<T, E>?` that a null test has proved
        // present is read as its result (ERR-12), and is tested as one.
        // The proof may stand before the condition, or be the left
        // operand of the connective the test is the right operand of:
        // `outcome != null && is_ok(outcome)`.
        let tagged = |local: LocalId, known: &[Fact]| {
            let binding = &self.flow.locals()[local];
            let present = Fact::Present(local);
            let present = self.flow.present().contains(&present) || known.contains(&present);
            let ty = match payload(local) {
                Type::Nullable(inner) if present => inner,
                ty => ty,
            };
            // A deferred projection retains this lexical fact and checks
            // that its read settled to an ordinary result binding.
            immutable(local)
                && match ty {
                    Type::Result { .. } => {
                        binding.category == ValueCategory::Value || self.deferred_presence(local)
                    }
                    Type::Unknown | Type::Hole => self.deferred_presence(local),
                    _ => false,
                }
        };
        null_tests(
            condition,
            &Proofs {
                binding: &|value| self.proof_binding(value),
                refinable: &refinable,
                lifted_test: &|local| {
                    self.modes.graph() && self.flow.locals()[local].category != ValueCategory::Value
                },
                tagged: &tagged,
                inputs: &|| self.temporal_inputs(),
                child_guard: &|operation, child| self.child_guard_facts(operation, child),
                pack_guard: &|operation, entry| self.direct_pack_guard_facts(operation, entry),
                met: &|paths| self.facts_met(paths),
            },
            &[],
        )
    }

    /// The temporal inputs of the function being read: its parameters
    /// that are not `const` (FN-1). A parameter's local has its
    /// position among the parameters.
    pub(super) fn temporal_inputs(&self) -> Vec<LocalId> {
        (0..self.env.signature.parameters.len())
            .filter(|&local| self.is_temporal_input(local))
            .collect()
    }
}

/// What [`null_tests`] asks of the function a condition is read in.
struct Proofs<'p> {
    /// The name a test of a value proves its fact of (ERR-3, ERR-12).
    binding: &'p dyn Fn(&Expr) -> Option<LocalId>,
    /// Which bindings a null test proves anything of.
    refinable: &'p dyn Fn(LocalId) -> bool,
    /// EXPR-34.8: a lifted test gives no non-null fact.
    lifted_test: &'p dyn Fn(LocalId) -> bool,
    /// Which bindings a tag test proves anything of, given what is
    /// known.
    tagged: &'p dyn Fn(LocalId, &[Fact]) -> bool,
    /// Every temporal input, for a `valid()` written with no argument.
    inputs: &'p dyn Fn() -> Vec<LocalId>,
    /// The admission facts from a guard on a child (TIME-1, TIME-4).
    child_guard: &'p dyn Fn(EndpointOperation, &Expr) -> Vec<Fact>,
    /// The admission facts from a guard on a direct pack entry (FN-19, TIME-4).
    pack_guard: &'p dyn Fn(EndpointOperation, &Expr) -> Vec<Fact>,
    /// What holds where paths meet ([`Typer::facts_met`]).
    met: &'p dyn Fn(&[&[Fact]]) -> Vec<Fact>,
}

/// What a condition proves: where it holds, and where it does not.
/// `refinable` says which bindings a null test proves anything of, and
/// `inputs` gives every temporal input, for a `valid()` written with no
/// argument.
///
/// ERR-12: a binding "tested directly against null": `value != null`,
/// `value == null`, with the `null` on either side. TIME-4: "A guard is
/// a test of `valid(input)` or of `modified(input)`, on the input by its
/// name". ERR-3: "Track
/// negation, short-circuit paths". A test of anything else, a field or
/// a call, proves nothing.
fn null_tests(condition: &Expr, proofs: &Proofs, assumed: &[Fact]) -> (Vec<Fact>, Vec<Fact>) {
    let Proofs {
        binding,
        refinable,
        lifted_test,
        tagged,
        inputs,
        child_guard,
        pack_guard,
        ..
    } = proofs;
    match &condition.kind {
        // `valid(value)`, `valid([a, b])`, `valid()`: every endpoint
        // named is valid where it holds. Where it does not, one of them
        // is not, and nothing is proved of any.
        // TIME-9: `all_valid` is true "where every one is" valid, and
        // so the collection with them, as `valid` proves it; and
        // TIME-1: "`all_valid(parts)` admits every child".
        ExprKind::Endpoint {
            operation: operation @ (EndpointOperation::Valid | EndpointOperation::AllValid),
            inputs: named,
        } => {
            let valid = match named {
                Some(named) => named.clone(),
                None => inputs(),
            };
            let mut facts: Vec<Fact> = valid.iter().copied().map(Fact::Valid).collect();
            if *operation == EndpointOperation::AllValid {
                facts.extend(valid.into_iter().map(children::all_valid_fact));
            }
            (facts, Vec::new())
        }
        // TIME-4: "A guard is a test of `valid(input)` or of
        // `modified(input)`, on the input by its name ... An input is
        // not modified without being valid, so `modified` of it guards
        // what `valid` of it does; `modified(a, b)`, which holds where
        // either is, guards neither." Nor does `modified()`, of every
        // input, or `modified([])`, of none.
        ExprKind::Endpoint {
            operation: EndpointOperation::Modified,
            inputs: Some(named),
        } => match named.as_slice() {
            [input] => (vec![Fact::Valid(*input)], Vec::new()),
            _ => (Vec::new(), Vec::new()),
        },
        // The same direct-input guards keep the key of each selected
        // temporal pack entry (FN-19, TIME-4).
        ExprKind::PackedEndpoint { operation, inputs }
            if matches!(
                operation,
                EndpointOperation::Valid | EndpointOperation::AllValid
            ) || (*operation == EndpointOperation::Modified && inputs.len() == 1) =>
        {
            let mut facts = Vec::new();
            for input in inputs {
                if let ExprKind::EndpointOf(local) = input.kind {
                    facts.push(Fact::Valid(local));
                    if *operation == EndpointOperation::AllValid {
                        facts.push(children::all_valid_fact(local));
                    }
                } else {
                    facts.extend(pack_guard(*operation, input));
                }
            }
            (facts, Vec::new())
        }
        // TIME-4: "A child's guard is a test of `all_valid` of its
        // input, or of `valid` or `modified` of the child as the read
        // names it, `valid(parts[1])` for `parts[1]`". `modified` of it
        // proves what `valid` of it does. One known only when the
        // program runs proves nothing here.
        ExprKind::ChildEndpoint {
            operation:
                operation @ (EndpointOperation::Valid
                | EndpointOperation::AllValid
                | EndpointOperation::Modified),
            child,
        } => (child_guard(*operation, child), Vec::new()),
        // ERR-3: a binding "gains its tag fact from a direct
        // `is_ok`/`is_err` guard on it by its name: where `is_ok` holds
        // it is a success and where it does not a failure, and `is_err`
        // the reverse."
        ExprKind::TagTest { success, value } => {
            let Some(local) = binding(value).filter(|local| tagged(*local, assumed)) else {
                return (Vec::new(), Vec::new());
            };
            let (success_where, failure_where) =
                (vec![Fact::Success(local)], vec![Fact::Failure(local)]);
            if *success {
                (success_where, failure_where)
            } else {
                (failure_where, success_where)
            }
        }
        // EXPR-34.9: the cast connection is present on just one path.
        ExprKind::CastPresence { value, present } => {
            let facts = binding(value).map(Fact::Present).into_iter().collect();
            if *present {
                (facts, Vec::new())
            } else {
                (Vec::new(), facts)
            }
        }
        // EXPR-34, condition 4: a binding "tested by its name, is an S where
        // the test holds", and "whatever S is, a test that holds proves a
        // nullable binding not null". "Where the test does not hold it
        // proves nothing."
        ExprKind::StructTest { value, of, proves } => {
            let Some(local) = binding(value) else {
                return (Vec::new(), Vec::new());
            };
            let present = (refinable(local) && !lifted_test(local)).then_some(Fact::Present(local));
            let proved = proves.then(|| Fact::Struct(local, of.clone()));
            (present.into_iter().chain(proved).collect(), Vec::new())
        }
        ExprKind::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => {
            let (when_true, when_false) = null_tests(operand, proofs, assumed);
            (when_false, when_true)
        }
        ExprKind::Binary {
            operator,
            left,
            right,
            ..
        } => binary_facts(*operator, left, right, proofs, assumed),
        _ => (Vec::new(), Vec::new()),
    }
}

/// ERR-3, ERR-12: combine the facts on each path through a binary test.
fn binary_facts(
    operator: BinaryOperator,
    left: &Expr,
    right: &Expr,
    proofs: &Proofs,
    assumed: &[Fact],
) -> (Vec<Fact>, Vec<Fact>) {
    let Proofs {
        binding,
        refinable,
        met,
        ..
    } = proofs;
    let both = |first: Vec<Fact>, second: Vec<Fact>| -> Vec<Fact> { met(&[&first, &second]) };
    let either = |mut first: Vec<Fact>, second: Vec<Fact>| -> Vec<Fact> {
        first.extend(second);
        first
    };
    match operator {
        BinaryOperator::Equal | BinaryOperator::NotEqual => {
            let tested = match (&left.kind, &right.kind) {
                (_, ExprKind::Literal(Value::Null)) => left,
                (ExprKind::Literal(Value::Null), _) => right,
                _ => return (Vec::new(), Vec::new()),
            };
            let Some(local) = binding(tested).filter(|local| refinable(*local)) else {
                return (Vec::new(), Vec::new());
            };
            match operator {
                BinaryOperator::NotEqual => (vec![Fact::Present(local)], Vec::new()),
                _ => (Vec::new(), vec![Fact::Present(local)]),
            }
        }
        // Both hold where `&&` does; one or other fails where it
        // does not.
        BinaryOperator::And => {
            // The right operand is evaluated where the left
            // holds: what the left proves is known there.
            let (left_true, left_false) = null_tests(left, proofs, assumed);
            let known = [assumed, left_true.as_slice()].concat();
            let (right_true, right_false) = null_tests(right, proofs, &known);
            (either(left_true, right_true), both(left_false, right_false))
        }
        BinaryOperator::Or => {
            // The right operand is evaluated where the left does
            // not hold.
            let (left_true, left_false) = null_tests(left, proofs, assumed);
            let known = [assumed, left_false.as_slice()].concat();
            let (right_true, right_false) = null_tests(right, proofs, &known);
            (both(left_true, right_true), either(left_false, right_false))
        }
        _ => (Vec::new(), Vec::new()),
    }
}
