//! What a call's two literal passes leave of its candidates: one takes every
//! integer literal as an `i64`, one takes it as an `f64` where a candidate
//! does (GEN-5 R1 and R3). And whether a candidate its `requires` excludes
//! counts at R3 (GEN-5j).

use super::adapting::{WrittenTypes, adapts, literal_call_places};
use super::pack_literals::{Found, PackLiteralSearch};
use super::*;
use crate::body::terms::{Primitive, TypeConstructor};
use crate::hir::dictionary_entries;
use crate::values::fit::{arithmetic, negated, written_place};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::selection::LiteralReading;

/// A contextual read may widen an integer literal at any depth (EXPR-5).
/// The constant reader decides whether each expression fits the new type.
/// Other parts keep their resolved values, including an implied enum member
/// whose nominal identity was resolved at the public parameter.
pub(super) fn widens_default_literals(public: &ConstantValue, fitted: &ConstantValue) -> bool {
    let both = (public, fitted);
    match both {
        (ConstantValue::Int(_), ConstantValue::Float(_)) => true,
        (ConstantValue::List(public), ConstantValue::List(fitted))
        | (ConstantValue::Tuple(public), ConstantValue::Tuple(fitted)) => {
            public.len() == fitted.len()
                && public
                    .iter()
                    .zip(fitted)
                    .all(|(public, fitted)| widens_default_literals(public, fitted))
        }
        // EXPR-9: the two readings of one literal may hold their entries in
        // different orders, so each stands beside the one written where it is.
        (ConstantValue::Set(public, here), ConstantValue::Set(fitted, there))
        | (ConstantValue::Dict(public, here), ConstantValue::Dict(fitted, there))
            if here.len() == public.len() && public.len() == fitted.len() =>
        {
            let fitted: HashMap<_, _> = there.iter().zip(fitted).collect();
            here.iter().zip(public).all(|(at, public)| {
                (fitted.get(at)).is_some_and(|fitted| widens_default_literals(public, fitted))
            }) || both.0.same(both.1) == Some(true)
        }
        _ => public.same(fitted) == Some(true),
    }
}

/// True when an integer literal was widened among the entries of a
/// sequence, a tuple or a tagged payload, or the arguments of a constructor or
/// a function's call that takes its generic arguments from its place, at any
/// depth. An argument whose type the call writes is left out, and one that it
/// leaves to its place is not (GEN-8). A literal widened inside another call
/// by name among the entries is that call's, and is not counted; one widened
/// under a symbol that is core's own arithmetic is. `value` is what `node` was
/// read as.
///
/// `first` is its first reading, with nothing expected of it. A literal of
/// an argument that is an `f64` there too, as one beside an empty list in a
/// `tuple<list<A>, f64>` field, is widened by the field and not by the
/// candidate (GEN-5h.2, #4394).
pub(super) fn widens_an_entry(
    program: &Program,
    node: &SourceUse,
    first: Option<&Expr>,
    value: &Expr,
) -> bool {
    let types = WrittenTypes::new(node);
    let entries = Widening {
        program,
        types: &types,
        in_argument: false,
    };
    entries.found(first, value)
}

/// The walk of [`widens_an_entry`] through both readings.
#[derive(Clone, Copy)]
struct Widening<'w, 'n> {
    program: &'w Program,
    /// What the calls and callbacks write of their own types.
    types: &'w WrittenTypes<'n>,
    /// Whether the value is an argument of a constructor or a call, or a part
    /// of one.
    in_argument: bool,
}

impl Widening<'_, '_> {
    fn found(self, first: Option<&Expr>, value: &Expr) -> bool {
        // ERR-12, ERR-15: fitting may introduce a read around either reading.
        if let Some(
            ExprKind::NullRead { value: first, .. }
            | ExprKind::Raised { result: first, .. }
            | ExprKind::OrNull { result: first, .. },
        ) = first.map(|first| &first.kind)
        {
            return self.found(Some(first), value);
        }
        let float = Type::Scalar(Scalar::F64);
        match &value.kind {
            // A whole nullable boxed as any is no numeric widening (TYPE-8).
            ExprKind::Widen(_) => {
                let before = first.is_some_and(|first| {
                    matches!(first.kind, ExprKind::Widen(_)) && first.ty == float
                });
                value.ty == float && !(self.in_argument && before)
            }
            // CTRL-10, ERR-12: taking the payload of a nullable conditional
            // still counts any literal widened while fitting its branches.
            // ERR-15: so does taking the value of the result that a call gives.
            ExprKind::NullRead { value, .. }
            | ExprKind::Raised { result: value, .. }
            | ExprKind::OrNull { result: value, .. } => self.found(first, value),
            // ERR-2: compare the same written payload in both readings.
            ExprKind::Tagged { success, payload } => {
                let first = match first.map(|first| &first.kind) {
                    Some(ExprKind::Tagged {
                        success: first_success,
                        payload: first,
                    }) if first_success == success => Some(first.as_ref()),
                    _ => None,
                };
                self.found(first, payload)
            }
            // TYPE-16d: a tuple written out for a tuple's delta.
            ExprKind::Delta { .. } if let Some(tuple) = widened_tuple(value) => {
                self.found(first, tuple)
            }
            ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => {
                let first = match first.map(|first| &first.kind) {
                    Some(ExprKind::Sequence(first) | ExprKind::Tuple(first)) => {
                        first.iter().collect()
                    }
                    _ => Vec::new(),
                };
                self.any_found(first, entries.iter().collect())
            }
            ExprKind::Construct { .. }
            | ExprKind::Call {
                callee: Callee::Function { .. },
                ..
            } => {
                let first = first.and_then(|first| same_callee(first, value));
                let entries = Self {
                    in_argument: true,
                    ..self
                };
                let mut arguments =
                    super::adapting::placed_arguments(self.program, self.types, value);
                arguments.any(|(index, argument)| {
                    let first = first.and_then(|first| first.get(index));
                    entries.found(first.map(|first| &first.value), argument)
                })
            }
            // Either side of a pair: `["a": 1]` where an `f64` is asked for.
            // EXPR-9: its place can turn a sequence of tuples into pairs.
            ExprKind::Pairs(_) => {
                let sides = |value| {
                    dictionary_entries(value)
                        .flat_map(|(key, value)| [key, value])
                        .collect()
                };
                let first = first.filter(|first| {
                    matches!(first.kind, ExprKind::Pairs(_) | ExprKind::Sequence(_))
                });
                self.any_found(first.map(sides).unwrap_or_default(), sides(value))
            }
            // The value of a block, and of each branch of an `if`.
            ExprKind::Block { .. } | ExprKind::If { .. } => {
                let first = first.and_then(|first| first.kind.branch_values());
                let values = value.kind.branch_values().unwrap_or_default();
                self.any_found(first.unwrap_or_default(), values)
            }
            // A symbol among the entries is read with the entry's type as
            // its place, so that core's own arithmetic over literals may
            // widen them: the `1` of `[-1]`, the `1` and `2` of `[1 + 2]`,
            // where an `f64` is asked for. That is the entry's widening.
            _ => {
                if let Some(value) = negated(value) {
                    return self.found(first.and_then(negated), value);
                }
                arithmetic(value).is_some_and(|(_, left, right)| {
                    let first = first.and_then(arithmetic);
                    let first = first.map(|(_, left, right)| vec![left, right]);
                    self.any_found(first.unwrap_or_default(), vec![left, right])
                })
            }
        }
    }

    /// The same for any of `values`, each beside its own first reading where
    /// `first` has as many.
    fn any_found(self, first: Vec<&Expr>, values: Vec<&Expr>) -> bool {
        let alike = first.len() == values.len();
        (values.into_iter().enumerate())
            .any(|(index, value)| self.found(alike.then(|| first[index]), value))
    }
}

/// TYPE-16d: the tuple that a place widened to its delta
/// ([`as_tuple_delta`](crate::values::fit::as_tuple_delta)). The two then
/// stand at one location. A `delta<...>(...)` written out stands around its
/// arguments and writes its own type, so its literals are not the place's.
fn widened_tuple(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Delta { arguments } => match arguments.as_slice() {
            [tuple] if tuple.value.at == value.at => Some(&tuple.value),
            _ => None,
        },
        _ => None,
    }
}

/// The arguments of `first`, where it makes the struct or calls the function
/// that `value` does, with as many.
fn same_callee<'e>(first: &'e Expr, value: &Expr) -> Option<&'e [hir::Argument]> {
    let (arguments, given) = match (&first.kind, &value.kind) {
        (
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                ..
            },
            ExprKind::Construct {
                module: own_module,
                declaration: own,
                arguments: given,
                ..
            },
        ) if (module, declaration) == (own_module, own) => (arguments, given),
        (
            ExprKind::Call {
                callee, arguments, ..
            },
            ExprKind::Call {
                callee: own,
                arguments: given,
                ..
            },
        ) if callee.declaration() == own.declaration() => (arguments, given),
        _ => return None,
    };
    (arguments.len() == given.len()).then_some(arguments)
}

/// GEN-5h.4 (R7) in a value written out: keep in `widest` the candidates
/// that take as an `f64` every integer literal whose place the candidates
/// differ in. `values` are those that stand at one place, as the entries of
/// a list share the place of its element, and `types` holds what each
/// candidate expects there. False where they differ in anything but such
/// literals, so also where no literal stands at a place they differ in.
fn retain_float_entries(
    program: &Program,
    values: Vec<&Expr>,
    types: &[&Type],
    widest: &mut Vec<usize>,
) -> bool {
    if types.iter().all(|ty| *ty == types[0]) {
        return true;
    }
    // What each candidate reads the written parts as. A literal itself and a
    // call, which may give a delta, are judged by the place they have.
    let places: Vec<_> = types.iter().map(|ty| written_place(ty)).collect();
    let own_places = types;
    let types: &[&Type] = &places.iter().collect::<Vec<_>>();
    let mut literal = false;
    let mut call_literal = false;
    let mut aggregates = Vec::new();
    // Each value yet to look at, and whether it is an operand of core's own
    // arithmetic, which is read in its entry's place (`widens_an_entry`).
    let mut open: Vec<_> = values.into_iter().map(|value| (value, false)).collect();
    while let Some((value, operand)) = open.pop() {
        if is_integer_literal(value) {
            literal = true;
        } else if let Some(values) = value.kind.branch_values() {
            // CTRL-10: each branch has the place of the whole.
            open.extend(values.into_iter().map(|value| (value, operand)));
        } else if value.ty == Type::Scalar(Scalar::I64)
            && let Some(inner) = negated(value)
        {
            open.push((inner, true));
        } else if value.ty == Type::Scalar(Scalar::I64)
            && let Some((_, left, right)) = arithmetic(value)
        {
            // GEN-5h.4: only an integer expression can change reading here.
            // For example, 1 / 2 already gives f64 with two i64 operands.
            open.extend([(left, true), (right, true)]);
        } else {
            match &value.kind {
                // A null takes any `T?`, so it tells nothing of the place.
                ExprKind::Literal(hir::Value::Null) => {}
                ExprKind::Tuple(_)
                | ExprKind::Sequence(_)
                | ExprKind::Pairs(_)
                | ExprKind::Tagged { .. }
                | ExprKind::Construct {
                    infer_types: true, ..
                } => {
                    aggregates.push(value);
                }
                ExprKind::Call { .. } if adapts(program, value) => {
                    // GEN-5h.4: a fixed operand such as id(n) can stand beside
                    // a widened literal. Discard any partial narrowing on failure.
                    if operand && whole(&value.ty) {
                        let mut trial = widest.clone();
                        if retain_float_arguments(program, value, own_places, &mut trial) {
                            *widest = trial;
                            call_literal = true;
                        }
                    } else if retain_float_arguments(program, value, own_places, widest) {
                        call_literal = true;
                    } else {
                        return false;
                    }
                }
                // The `n` of `n + 1` stays the type it has, whichever
                // candidate of `add_` the place selects.
                _ if operand && whole(&value.ty) => {}
                _ => return false,
            }
        }
    }
    if literal {
        widest.retain(|&index| accepts_float(own_places[index]));
    }
    if aggregates.is_empty() {
        return literal || call_literal;
    }
    if matches!(aggregates[0].kind, ExprKind::Tagged { .. }) {
        return retain_float_payloads(program, aggregates, types, widest);
    }
    if let ExprKind::Construct {
        module,
        declaration,
        ..
    } = aggregates[0].kind
    {
        return retain_float_fields(program, (module, declaration), &aggregates, types, widest);
    }
    // A dictionary written out: pairs, or a sequence read as them.
    let keys = parts(types, |ty| match ty {
        Type::Dict { key, .. } => Some(key),
        _ => None,
    });
    let items = parts(types, |ty| match ty {
        Type::Dict { value, .. } => Some(value),
        _ => None,
    });
    if let (Some(keys), Some(items)) = (keys, items) {
        let (own_keys, own_items) = aggregates.into_iter().flat_map(dictionary_entries).unzip();
        return retain_float_entries(program, own_keys, &keys, widest)
            && retain_float_entries(program, own_items, &items, widest);
    }
    if let Type::Tuple(places) = types[0] {
        return (0..places.len()).all(|index| {
            let types = parts(types, |ty| match ty {
                Type::Tuple(other) if other.len() == places.len() => other.get(index),
                _ => None,
            });
            let entries = aggregates.iter().map(|value| match &value.kind {
                ExprKind::Tuple(entries) => entries.get(index),
                _ => None,
            });
            // Collecting options stops at the first `None`.
            let entries: Option<Vec<_>> = entries.collect();
            types.zip(entries).is_some_and(|(types, entries)| {
                retain_float_entries(program, entries, &types, widest)
            })
        });
    }
    let extent = match types[0] {
        Type::List { size, .. } => size.as_ref(),
        _ => None,
    };
    let elements = parts(types, |ty| match ty {
        Type::List { element, size } if size.as_ref() == extent => Some(element),
        _ => None,
    })
    .or_else(|| {
        parts(types, |ty| match ty {
            Type::Set(element) => Some(element),
            _ => None,
        })
    });
    let entries: Option<Vec<_>> = aggregates
        .into_iter()
        .map(|value| match &value.kind {
            ExprKind::Sequence(entries) => Some(entries),
            _ => None,
        })
        .collect();
    elements.zip(entries).is_some_and(|(elements, entries)| {
        let entries = entries.into_iter().flatten().collect();
        retain_float_entries(program, entries, &elements, widest)
    })
}

/// ERR-2, GEN-5h.4: successes and failures have separate payload places.
fn retain_float_payloads(
    program: &Program,
    aggregates: Vec<&Expr>,
    types: &[&Type],
    widest: &mut Vec<usize>,
) -> bool {
    let mut successes = Vec::new();
    let mut failures = Vec::new();
    for entry in aggregates {
        match &entry.kind {
            ExprKind::Tagged { success, payload } => {
                let entries = if *success {
                    &mut successes
                } else {
                    &mut failures
                };
                entries.push(payload.as_ref());
            }
            _ => return false,
        }
    }
    [(true, successes), (false, failures)]
        .into_iter()
        .all(|(success, entries)| {
            parts(types, |ty| match ty {
                Type::Result { value, error } => Some(if success { value } else { error }),
                _ => None,
            })
            .is_some_and(|types| retain_float_entries(program, entries, &types, widest))
        })
}

/// GEN-2b, GEN-5h.2,4: infer each written argument's place from each
/// candidate's result context. Calls sharing a place can order their
/// arguments differently, so compare each call in its own written order.
fn retain_float_arguments(
    program: &Program,
    call: &Expr,
    types: &[&Type],
    widest: &mut Vec<usize>,
) -> bool {
    let ExprKind::Call { arguments, .. } = &call.kind else {
        return false;
    };
    let Some(places) = literal_call_places(program, call, types) else {
        return false;
    };
    let mut differs = false;
    for (index, argument) in arguments.iter().enumerate() {
        let given: Vec<_> = places
            .iter()
            .map(|places| places.get(index).and_then(Option::as_ref))
            .collect();
        // A parameter independent of the result can be unknown throughout.
        if given.iter().all(|place| *place == given[0]) {
            continue;
        }
        let Some(given) = given.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };
        if !retain_float_entries(program, vec![&argument.value], &given, widest) {
            return false;
        }
        differs = true;
    }
    differs
}

/// GEN-5h.2: the field's place comes from each candidate's specialization
/// of the same constructor. An omitted field supplies no literal evidence.
fn retain_float_fields(
    program: &Program,
    (module, declaration): (usize, usize),
    constructors: &[&Expr],
    types: &[&Type],
    widest: &mut Vec<usize>,
) -> bool {
    let fields: Option<Vec<_>> = types
        .iter()
        .map(|ty| constructor_field_places(program, (module, declaration), ty))
        .collect();
    let Some(fields) = fields else { return false };
    let written: Option<Vec<_>> = constructors
        .iter()
        .map(|value| match &value.kind {
            ExprKind::Construct {
                module: m,
                declaration: d,
                arguments,
                ..
            } if (*m, *d) == (module, declaration) => Some(arguments),
            _ => None,
        })
        .collect();
    let Some(written) = written else { return false };
    (0..fields[0].len()).all(|slot| {
        let types: Vec<_> = fields.iter().map(|fields| &fields[slot]).collect();
        let entries = written
            .iter()
            .flat_map(|arguments| arguments.iter())
            .filter(|argument| argument.parameter == Some(slot))
            .map(|argument| &argument.value)
            .collect();
        retain_float_entries(program, entries, &types, widest)
    })
}

/// The part of each of `types` that `of` gives; `None` where one of them has
/// no such part.
fn parts<'t>(
    types: &[&'t Type],
    of: impl Fn(&'t Type) -> Option<&'t Type>,
) -> Option<Vec<&'t Type>> {
    // Collecting options stops at the first `None`.
    types.iter().map(|ty| of(ty)).collect()
}

/// GEN-5h.2, ERR-15, GEN-5i,j: a literal may also be inside a constructor
/// or function call that has a type alone but can take another from its place.
pub(super) fn has_literals(given: &[Given]) -> bool {
    given.iter().any(|argument| {
        argument.by_place || argument.alone.is_some() || is_integer_literal(&argument.value)
    })
}

/// GEN-5j: a generic value written in an input type is part of that type.
/// So is one written in the result type alone, which the requested output
/// binds before the inputs are fitted (GEN-5c; ruled in #4775).
fn option_locations(signature: &Signature) -> impl Iterator<Item = Location> + '_ {
    signature
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
        .filter(|generic| {
            !signature
                .parameters
                .iter()
                .map(|parameter| &parameter.ty)
                .chain(&signature.result)
                .any(|ty| mentions(ty, &[generic.at]))
        })
        .map(|generic| generic.at)
}

/// GEN-5j: a constant in a parent type (T is Sized<K>) belongs to
/// the type test. A separate guard on K still counts, even under !.
fn guards_option(program: &Program, condition: &SourceUse, options: &[Location]) -> bool {
    if options.is_empty() {
        return false;
    }
    let term = condition.condition_term();
    match term.predicate() {
        Some(Predicate::Is) => false,
        Some(Predicate::Not) => term
            .operand(Operand::Sole)
            .is_some_and(|side| guards_option(program, &side, options)),
        Some(Predicate::And | Predicate::Or) => {
            term.predicate_pair().is_some_and(|(left, right)| {
                guards_option(program, &left, options) || guards_option(program, &right, options)
            })
        }
        _ => term.generic_reads(program).any(|at| options.contains(&at)),
    }
}

impl Admissions<'_> {
    /// What R1 and R3 leave of `self`, admitted with every integer literal
    /// an `i64`, and `widened`, admitted with one taken as an `f64`, and
    /// whether that is `widened` (GEN-5f, GEN-5h, GEN-5i). A candidate not
    /// told of either way counts where it could still change that.
    pub(super) fn settle_literals(mut self, mut widened: Self) -> (Self, bool) {
        let reads = |admitted: &Self| admitted.known.iter().map(|(reads, _)| reads.len()).min();
        let (kept, fewer) = (reads(&self), reads(&widened));
        let left = selection::literal_reading(kept, self.fits, fewer);
        if left == LiteralReading::Widened {
            widened.untold |= self.untold;
            return (widened, true);
        }
        if left == LiteralReading::Neither {
            self.known.clear();
            self.possible
                .retain(|(reads, _)| fewer.is_some_and(|fewer| *reads <= fewer));
        }
        let settled = reads(&self).or(self.fits);
        self.untold |= (widened.possible.iter())
            .any(|(reads, _)| settled.is_none_or(|settled| *reads < settled));
        (self, false)
    }
}

/// What a candidate's `requires` comes to by the conditions that count with
/// its types (GEN-5j).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum TypeCondition {
    Holds,
    Fails,
    /// It turns on a condition that does not count with them: a quantifier,
    /// or a condition on an option.
    Open,
    /// It turns on a condition on a type that this trial cannot tell.
    Untold,
}

impl<'a> Typer<'a> {
    /// GEN-5i, GEN-5j: even when the operator's guard refused the call
    /// before the candidate's guard, the candidate's type conditions
    /// can rule out the integer reading at R3. This check leaves the
    /// admission verdict and the defaults read at A6 unchanged.
    pub(super) fn counts_for_literals(
        &mut self,
        trial: &CandidateTrial<'_>,
        admits: &Admits,
    ) -> bool {
        match admits {
            Admits::Misfit | Admits::No => false,
            Admits::Yes | Admits::Unknown(_) => true,
            Admits::Guarded | Admits::PublicRefusal => {
                let (widening, _) = trial.fit;
                if widening || !has_literals(trial.given) {
                    return true;
                }
                // GEN-18: use the same law answers as guard_facts, even
                // when the public guard skipped the candidate's options.
                let program = self.env.program;
                let (module, index) = trial.candidate;
                let candidate = &program.modules[module].declarations[index];
                let Some(condition) = candidate.requirement(program) else {
                    return true;
                };
                let laws = self.candidate_laws(
                    trial.candidate,
                    trial.taken,
                    &condition,
                    trial.given,
                    trial.bound,
                );
                self.types_told(
                    trial.candidate,
                    trial.declared,
                    (trial.generics, trial.type_packs),
                    &laws,
                ) != TypeCondition::Fails
            }
        }
    }

    /// GEN-5i, GEN-5j. An option or quantified guard can reject an
    /// otherwise fitting literal reading.
    pub(super) fn has_value_guard(
        &self,
        signature: &Signature,
        condition: &SourceUse,
        has_packs: bool,
    ) -> bool {
        let options: Vec<_> = option_locations(signature).collect();
        let option_guard = guards_option(self.env.program, condition, &options);
        let pack_operand = |node: SourceUse| match node.term() {
            Term::Iterate {
                collect: CollectionMode::All | CollectionMode::Any,
                ..
            }
            | Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::PackMember)),
                ..
            } => true,
            // A bare member in a constraint can also be an index.
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } => self
                .env
                .program
                .written_of(node.owner, node.used)
                .is_some_and(|read| matches!(read.ty, Type::PackMember { .. })),
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => crate::values::requirements::pack_view(node)
                .is_some_and(|(view, _)| view.bare_name() == Some("arg_keys")),
            _ => false,
        };
        // GEN-10: the `field_types(S)` view is read of the candidate's
        // generic arguments, a pack or none.
        let quantified = (has_packs && condition.operations().any(pack_operand))
            || condition
                .operations()
                .any(|node| crate::values::requirements::over_fields(&node));
        option_guard || quantified
    }

    /// GEN-5: "Among candidates that tie and differ only in which
    /// integer literals they take as an `f64`, the one that takes every
    /// one of them as an `f64` is selected." So `1 + 2` where an `f64`
    /// is expected is the candidate for two `f64`, and not a tie with
    /// those that widen one literal.
    ///
    /// `selected` is the tied candidates, and is left as it is where
    /// they differ in anything else, or no one of them widens every
    /// literal.
    pub(super) fn prefer_widened(
        &self,
        public: &Signature,
        selected: &mut Vec<Chosen<'a>>,
        given: &[Given],
    ) {
        if selected
            .iter()
            .any(|chosen| chosen.taken.result != selected[0].taken.result)
        {
            return;
        }
        // GEN-5h.4, GEN-6g: omitted public slots have no literal to
        // distinguish them. Configuration parameters map by name.
        fn omitted<'s>(public: &Signature, chosen: &'s Chosen<'_>) -> Vec<Option<&'s Type>> {
            let mut supplied = vec![false; chosen.taken.parameters.len()];
            for slot in chosen.bound.iter().filter_map(|place| place.parameter()) {
                supplied[slot] = true;
            }
            public
                .candidate_parameters(&chosen.taken)
                .map(|slot| {
                    let slot = slot?;
                    (!supplied[slot]).then_some(&chosen.taken.parameters[slot].ty)
                })
                .collect()
        }
        let first = omitted(public, &selected[0]);
        if selected[1..]
            .iter()
            .any(|chosen| omitted(public, chosen) != first)
        {
            return;
        }
        // GEN-5h.4: ignore places on which all candidates agree. A
        // generic option has a fitted value in each chosen instance,
        // both for a written call and for a requirement without HIR.
        let mut widest: Vec<usize> = (0..selected.len()).collect();
        for (position, argument) in given.iter().enumerate() {
            let types: Vec<_> = selected
                .iter()
                .map(|chosen| {
                    argument_place_type(&chosen.taken, &chosen.type_packs, chosen.bound[position])
                })
                .collect();
            if types.iter().all(|ty| *ty == types[0]) {
                continue;
            }
            if matches!(selected[0].bound[position], Place::Generic(_)) {
                // GEN-5h.2,4: a winning reading must take every differing
                // entry as float. Comparing the fitted trees also handles
                // crossed tuples, where no candidate widens every entry.
                let values: Option<Vec<_>> = selected
                    .iter()
                    .map(|chosen| {
                        let Place::Generic(slot) = chosen.bound[position] else {
                            return None;
                        };
                        let Argument::Constant(value) = &chosen.generics[slot] else {
                            return None;
                        };
                        Some(&value.value)
                    })
                    .collect();
                let Some(values) = values else { return };
                widest.retain(|&index| {
                    values
                        .iter()
                        .all(|value| widens_default_literals(value, values[index]))
                });
            } else if !argument.by_place
                && argument.explicit.is_none()
                && is_integer_literal(&argument.value)
            {
                widest.retain(|&index| types[index].is_some_and(accepts_float));
            } else if (argument.by_place || argument.alone.is_some()) && argument.explicit.is_none()
            {
                // GEN-5h.2,4: each entry of a value written out is a place, and
                // each field of a constructor that takes its type from there.
                let types: Option<Vec<&Type>> = types.into_iter().collect();
                if !types.is_some_and(|types| {
                    retain_float_entries(
                        self.env.program,
                        vec![&argument.value],
                        &types,
                        &mut widest,
                    )
                }) {
                    return;
                }
            } else {
                return;
            }
        }
        // GEN-5e.3: a literal preference cannot reverse opposite
        // exact matches. Keep all widest readings so R8 can choose their phase.
        if !widest.is_empty()
            && widest.len() < selected.len()
            && widest.iter().all(|&index| {
                selected.iter().all(|other| {
                    self.exact_match(&selected[index], other, given, true) == Specific::Same
                })
            })
        {
            let mut position = 0;
            selected.retain(|_| {
                let keep = widest.binary_search(&position).is_ok();
                position += 1;
                keep
            });
        }
    }

    /// Whether the whole call shows that a candidate counts at R3 with its
    /// pack's literals read by type (GEN-5i, condition 1): it reads every
    /// sequence of every argument as the group does, and the operator's own
    /// conditions on types are told and do not fail (GEN-5j).
    pub(super) fn call_counts_by_type(
        &mut self,
        reading: &AdmissionReading<'_, '_>,
        tried: &BoundCandidate<'_, '_>,
        taken: &TakenCandidate<'_>,
    ) -> bool {
        let program = self.env.program;
        let (given, bound, packs) = (&*tried.given, &taken.bound[..], &taken.type_packs[..]);
        let alike = given.iter().zip(bound).all(|(argument, &place)| {
            let ty = parameter_type(&taken.signature, packs, place);
            !argument.by_place || reading.group.reads_alike(program, argument, ty)
        });
        if !alike {
            return false;
        }
        let (arguments, packs) = self.public_bindings(
            reading.operator,
            reading.public,
            (&taken.signature, (packs, bound)),
            (reading.wanted.place, reading.wanted.said),
            given,
        );
        let operator = (reading.operator.module, reading.operator.declaration);
        let laws = self.public_laws(reading, tried);
        let told = self.types_told(operator, reading.public, (&arguments, &packs), &laws);
        matches!(told, TypeCondition::Holds | TypeCondition::Open)
    }

    /// Whether the complete `reading` is shown to count at R3 though the
    /// `requires` fails with it (GEN-5i, condition 1): its conditions on
    /// types are told and do not fail, and it reads every sequence as the
    /// candidates of `group` do. One not shown either way is noted in
    /// `found`, and leaves the literals as they are without it: a call is
    /// refused only for a candidate that is known to count.
    pub(super) fn counts_by_type(
        &mut self,
        search: &PackLiteralSearch<'_>,
        group: CandidateGroup<'_, '_>,
        type_packs: &[hir::TypePackArgument],
        reading: &[Type],
        found: &mut Found,
    ) -> bool {
        if !self.may_reread() {
            found.spent = true;
            return false;
        }
        let told = self.search_told(search, type_packs);
        if told == TypeCondition::Fails {
            return false;
        }
        let shown = told != TypeCondition::Untold
            && search.literals.iter().zip(reading).all(|(literal, ty)| {
                let argument = &search.given[literal.position];
                !group.requires_reading() || group.reads_alike(self.env.program, argument, Some(ty))
            });
        found.unproven |= !shown;
        shown
    }

    /// [`Typer::types_told`] of the candidate with the literals read so far.
    pub(super) fn search_told(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
    ) -> TypeCondition {
        self.types_told(
            (search.module, search.declaration),
            search.signature,
            (search.generics, type_packs),
            &search.laws,
        )
    }

    /// GEN-5j: what the conditions of the `requires` of `callee` that count
    /// with its types come to. A quantifier, and a condition on an option, a
    /// value parameter that no parameter's type and no result type writes,
    /// do not count with them.
    pub(super) fn types_told(
        &mut self,
        callee: (usize, usize),
        signature: &Signature,
        generics: (&[Argument], &[hir::TypePackArgument]),
        laws: &[(crate::body::Site, Option<bool>)],
    ) -> TypeCondition {
        let program = self.env.program;
        let declaration = &program.modules[callee.0].declarations[callee.1];
        let Some(condition) = declaration.requirement(program) else {
            return TypeCondition::Holds;
        };
        let options: Vec<_> = option_locations(signature).collect();
        let mark = self.mark();
        // GEN-5i, GEN-18b: keep each assignment through the whole Boolean
        // expression, even where options split the two sites of a law.
        let told = self
            .consistent_laws(
                callee,
                laws,
                |typer, answers| {
                    Some(typer.type_condition_part(callee, generics, &condition, &options, answers))
                },
                |result| match result {
                    TypeCondition::Fails => Some(false),
                    TypeCondition::Untold => None,
                    TypeCondition::Open | TypeCondition::Holds => Some(true),
                },
            )
            .unwrap_or(TypeCondition::Untold);
        self.take_back(mark, false);
        told
    }

    /// [`Typer::types_told`] of one part of the condition (GEN-15).
    fn type_condition_part(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        part: &SourceUse,
        options: &[Location],
        laws: &[(crate::body::Site, Option<bool>)],
    ) -> TypeCondition {
        use TypeCondition::{Fails, Holds, Open, Untold};
        let program = self.env.program;
        let part = part.condition_term();
        if part.operations().all(|node| node.quantifier().is_none())
            && !guards_option(program, &part, options)
        {
            return match self.condition_part_holds(callee, generics, (laws, &[]), &part) {
                Some(true) => Holds,
                Some(false) => Fails,
                None => Untold,
            };
        }
        // The value that one side alone gives the whole, and the other one.
        let (settles, neither) = match part.predicate() {
            Some(Predicate::And) => (Fails, Holds),
            Some(Predicate::Or) => (Holds, Fails),
            Some(Predicate::Not) => {
                let Some(side) = part.operand(Operand::Sole) else {
                    return Untold;
                };
                return match self.type_condition_part(callee, generics, &side, options, laws) {
                    Holds => Fails,
                    Fails => Holds,
                    other => other,
                };
            }
            _ => return Open,
        };
        let mut sides = [Untold; 2];
        for (told, slot) in sides.iter_mut().zip([Operand::Left, Operand::Right]) {
            if let Some(side) = part.operand(slot) {
                *told = self.type_condition_part(callee, generics, &side, options, laws);
            }
        }
        [settles, Untold, Open]
            .into_iter()
            .find(|value| sides.contains(value))
            .unwrap_or(neither)
    }
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;

    /// EXPR-5, EXPR-9: a set and a dictionary widen entry by entry, also
    /// where the `f64` reading holds them in another order than the `i64`
    /// one does: `1e16` stands after `15.0`, and 10000000000000000 before 15.
    #[test]
    fn entries_in_braces_widen_where_they_are_written() {
        let file = SourceMap::new()
            .add("m.hgl", "{15, 10000000000000000}")
            .expect("a short source is taken");
        let at = |start| Location::new(file, Span::new(start, start + 1));
        let places = |from: u32| vec![at(from), at(from + 4)];
        fn entries(members: &[ConstantValue]) -> Vec<ConstantValue> {
            let entry = |key: &ConstantValue| {
                ConstantValue::Tuple(vec![key.clone(), ConstantValue::Bool(true)])
            };
            members.iter().map(entry).collect()
        }
        let whole = [15, 10_000_000_000_000_000].map(ConstantValue::Int);
        let wide = [15.0, 1e16].map(ConstantValue::Float);
        let other = [ConstantValue::Int(15), ConstantValue::Int(7)];
        for (public, fitted, another) in [
            (
                ConstantValue::set(whole.to_vec(), places(1)),
                ConstantValue::set(wide.to_vec(), places(1)),
                ConstantValue::set(other.to_vec(), places(1)),
            ),
            (
                ConstantValue::dictionary(entries(&whole), places(1)),
                ConstantValue::dictionary(entries(&wide), places(1)),
                ConstantValue::dictionary(entries(&other), places(1)),
            ),
        ] {
            assert!(widens_default_literals(&public, &fitted));
            assert!(!widens_default_literals(&fitted, &public));
            assert!(!widens_default_literals(&public, &another));
        }
        // One constant written at two places is itself.
        let (one, again) = [1, 9]
            .map(|from| ConstantValue::set(whole.to_vec(), places(from)))
            .into();
        assert!(widens_default_literals(&one, &again));
    }
}
