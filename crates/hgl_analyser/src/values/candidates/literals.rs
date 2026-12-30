//! What a call's two literal passes leave of its candidates: one takes every
//! integer literal as an `i64`, one takes it as an `f64` where a candidate
//! does (GEN-5 R1 and R3). And whether a candidate its `requires` excludes
//! counts at R3 (GEN-5j).

use super::*;
use crate::body::terms::{Primitive, TypeConstructor};
use crate::values::fit::{arithmetic, negated};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::selection::LiteralReading;
use crate::values::shared_packs::dictionary_entries;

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
/// sequence or a tuple written out, at any depth. A literal widened
/// inside a call by name among the entries is that call's, and is not
/// counted; one widened under a symbol that is core's own arithmetic
/// is.
pub(super) fn widens_an_entry(value: &Expr) -> bool {
    match &value.kind {
        // A whole nullable boxed as any is no numeric widening (TYPE-8).
        ExprKind::Widen(_) => value.ty == Type::Scalar(Scalar::F64),
        // CTRL-10, ERR-12: taking the payload of a nullable conditional
        // still counts any literal widened while fitting its branches.
        ExprKind::NullRead { value, .. } => widens_an_entry(value),
        ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => {
            entries.iter().any(widens_an_entry)
        }
        // Either side of a pair: `["a": 1]` where an `f64` is asked for.
        ExprKind::Pairs(entries) => entries
            .iter()
            .any(|(key, value)| widens_an_entry(key) || widens_an_entry(value)),
        // The value of a block, and of each branch of an `if`.
        ExprKind::Block { .. } | ExprKind::If { .. } => value
            .kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(widens_an_entry)),
        // A symbol among the entries is read with the entry's type as
        // its place, so that core's own arithmetic over literals may
        // widen them: the `1` of `[-1]`, the `1` and `2` of `[1 + 2]`,
        // where an `f64` is asked for. That is the entry's widening.
        _ => {
            negated(value).is_some_and(widens_an_entry)
                || arithmetic(value)
                    .is_some_and(|(_, left, right)| widens_an_entry(left) || widens_an_entry(right))
        }
    }
}

/// GEN-5h.2: a constructor takes its contextual fields from the candidate.
/// Compare the two readings at each literal. Settling an empty list in
/// one tuple slot says nothing about a fixed float in another (#4394).
pub(super) fn widens_constructor_fields(original: &Expr, fitted: &Expr) -> bool {
    widens_in_constructor(original, fitted, false)
}

fn widens_in_constructor(original: &Expr, fitted: &Expr, in_field: bool) -> bool {
    let compare = |old: &Expr, new: &Expr| widens_in_constructor(old, new, in_field);
    match (&original.kind, &fitted.kind) {
        // ERR-12: fitting may introduce a read around the conditional.
        (ExprKind::NullRead { value, .. }, _) => compare(value, fitted),
        (_, ExprKind::NullRead { value, .. }) => compare(original, value),
        (ExprKind::Tuple(old), ExprKind::Tuple(new))
        | (ExprKind::Sequence(old), ExprKind::Sequence(new)) => {
            old.iter().zip(new).any(|(old, new)| compare(old, new))
        }
        // EXPR-9: a dictionary place can turn a sequence of tuples
        // into pairs. Compare the same keys and values in both readings.
        (ExprKind::Sequence(_) | ExprKind::Pairs(_), ExprKind::Pairs(_)) => {
            dictionary_entries(original)
                .zip(dictionary_entries(fitted))
                .any(|((key, value), (new_key, new_value))| {
                    compare(key, new_key) || compare(value, new_value)
                })
        }
        // CTRL-10: only the value tails have the place of the whole.
        (_, ExprKind::Block { .. } | ExprKind::If { .. }) => original
            .kind
            .branch_values()
            .zip(fitted.kind.branch_values())
            .is_some_and(|(old, new)| old.into_iter().zip(new).any(|(a, b)| compare(a, b))),
        // EXPR-9, CTRL-10: a dictionary or a list containing a block can
        // reread entries with its own inferred type. That supplies an
        // expected struct and clears infer_types even in the first reading.
        // Compare the same declaration's fields in either case. Explicit
        // type arguments give the same widenings in both readings.
        (
            ExprKind::Construct {
                module,
                declaration,
                arguments: old,
                ..
            },
            ExprKind::Construct {
                module: new_module,
                declaration: new_declaration,
                arguments: new,
                ..
            },
        ) => {
            (module, declaration) == (new_module, new_declaration)
                && old.iter().zip(new).any(|(old, new)| {
                    old.parameter == new.parameter
                        && widens_in_constructor(&old.value, &new.value, true)
                })
        }
        // As in widens_an_entry, core arithmetic shares the literal's
        // place. A call by name settles its own operands.
        _ if in_field => {
            if let Some((a, b)) = negated(original).zip(negated(fitted)) {
                return compare(a, b);
            }
            if let Some(((_, a, b), (_, x, y))) = arithmetic(original).zip(arithmetic(fitted)) {
                return compare(a, x) || compare(b, y);
            }
            widens_an_entry(fitted) && !widens_an_entry(original)
        }
        _ => false,
    }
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
    let mut literal = false;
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
                | ExprKind::Construct {
                    infer_types: true, ..
                } => {
                    aggregates.push(value);
                }
                // The `n` of `n + 1` stays the type it has, whichever
                // candidate of `add_` the place selects.
                _ if operand && whole(&value.ty) => {}
                _ => return false,
            }
        }
    }
    if literal {
        widest.retain(|&index| accepts_float(types[index]));
    }
    if aggregates.is_empty() {
        return literal;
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
    if let Some(Type::Tuple(places)) = not_null(Some(types[0])) {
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
    let extent = match not_null(Some(types[0])) {
        Some(Type::List { size, .. }) => size.as_ref(),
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

/// The part of each of `types` that `of` gives, a `?` around the type left
/// out; `None` where one of them has no such part.
fn parts<'t>(
    types: &[&'t Type],
    of: impl Fn(&'t Type) -> Option<&'t Type>,
) -> Option<Vec<&'t Type>> {
    // Collecting options stops at the first `None`.
    types.iter().map(|ty| of(not_null(Some(ty))?)).collect()
}

/// GEN-5h: a literal can be an argument or part of one read by place.
pub(super) fn has_literals(given: &[Given]) -> bool {
    given
        .iter()
        .any(|argument| argument.by_place || is_integer_literal(&argument.value))
}

/// GEN-5j: a generic value written in an input type is part of that type.
fn option_locations(signature: &Signature) -> impl Iterator<Item = Location> + '_ {
    signature
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
        .filter(|generic| {
            !signature
                .parameters
                .iter()
                .any(|parameter| mentions(&parameter.ty, &[generic.at]))
        })
        .map(|generic| generic.at)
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
    /// GEN-5i, GEN-5j. An option or quantified guard can reject an
    /// otherwise fitting literal reading.
    pub(super) fn has_value_guard(
        &self,
        signature: &Signature,
        condition: &SourceUse,
        has_packs: bool,
    ) -> bool {
        let option_guard = option_locations(signature).any(|option| {
            condition
                .generic_reads(self.env.program)
                .any(|at| at == option)
        });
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
    pub(super) fn prefer_widened(&self, selected: &mut Vec<Chosen<'a>>, given: &[Given]) {
        if selected
            .iter()
            .any(|chosen| chosen.taken.result != selected[0].taken.result)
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
            } else if argument.by_place && argument.explicit.is_none() {
                // GEN-5h.2,4: each entry of a value written out is a place.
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
        let (given, bound, packs) = (&*tried.given, &tried.bound[..], &taken.type_packs[..]);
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
        let told = self.types_told(operator, reading.public, (&arguments, &packs), &[]);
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
                group.reads_alike(self.env.program, argument, Some(ty))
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
            &[],
        )
    }

    /// GEN-5j: what the conditions of the `requires` of `callee` that count
    /// with its types come to. A quantifier, and a condition on an option, a
    /// value parameter that no parameter's type writes, do not count with
    /// them.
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
        let told = self.type_condition_part(callee, generics, &condition, &options, laws);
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
            && !part.generic_reads(program).any(|at| options.contains(&at))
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
