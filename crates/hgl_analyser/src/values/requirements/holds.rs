//! Whether a condition holds: a `requires`, or a candidate's guard, read
//! against what a call gives (GEN-3, GEN-7, GEN-10, GEN-13, GEN-15,
//! GEN-17), and the laws it asks of a function (GEN-18). Part of
//! [`super`].

use super::*;
use crate::body::Slot;

/// Whether `==` or `!=` holds of two operands as constants, given what the
/// generic parameters and the names a quantifier binds stand for (GEN-3,
/// GEN-10).
pub(in crate::values) type ComparedOperands<'a> =
    dyn Fn(BinaryOperator, (&SourceUse, &SourceUse), &[(Location, &Argument)]) -> Option<bool> + 'a;

/// What a candidate's condition is checked against at a call.
pub(in crate::values) struct Condition<'c> {
    /// Declaration identities used to prove category facts of symbolic types.
    pub(in crate::values) program: &'c Program,
    /// The value an option has at the call: what the call gives it, or
    /// its default. `None` when it is no constant this pass reads.
    pub(in crate::values) value_of: &'c dyn Fn(&str) -> Option<ConstantValue>,
    /// GEN-7b: the parts of the condition that the `requires` of the
    /// declaration around the call settles for every generic argument it
    /// admits.
    pub(in crate::values) stated: &'c [StatedPart],
    /// What a constant the condition compares the option named with
    /// comes to, as a value of the option's type (`crate::constant`).
    /// `None` when it is no constant this pass reads.
    pub(in crate::values) constant: &'c dyn Fn(&SourceUse, &str) -> Option<ConstantValue>,
    /// Whether `==` or `!=` holds of two constants, computed ones included,
    /// with the call's values and a quantifier's keys in place. `None`
    /// where that is not told. A membership asks `==` of each member.
    pub(in crate::values) compares: &'c ComparedOperands<'c>,
    /// What a generic parameter of the candidate stands for at the
    /// call. `None` for a name that is no generic parameter of it.
    pub(in crate::values) type_of: &'c dyn Fn(&str) -> Option<Type>,
    /// The type a value parameter named so is declared with, `const N:
    /// list<i64>`, whatever value it is given (GEN-13b). `None` for one
    /// written without a type, and for one whose type is not known.
    pub(in crate::values) declared: &'c dyn Fn(&str) -> Option<Type>,
    /// What a type written in the condition means, the candidate's
    /// generic parameters in place. `None` for what is no type, or is
    /// not known.
    pub(in crate::values) annotation: &'c dyn Fn(&SourceUse) -> Option<Type>,
    /// Whether a named operator requirement written in the condition
    /// holds at the call (GEN-16). `None` when it cannot be told.
    pub(in crate::values) callable: &'c dyn Fn(&SourceUse) -> Option<bool>,
    /// The type an operand means, which may name a generic parameter of the
    /// caller: what the caller's `requires` states of it answers a category
    /// and a parent (GEN-3b, GEN-3e).
    pub(in crate::values) caller_type: &'c dyn Fn(&SourceUse) -> Option<Type>,
    /// GEN-10h: categories stated for the selected field.
    pub(in crate::values) field_category: &'c dyn Fn(&Type, Categories) -> Option<bool>,
    /// Set where a comparison is not told because a value it compares
    /// is one this compiler does not work out: a constant held by its
    /// name, or one not worked out. Such a constant is not taken as
    /// known, so a `requires` not told for it is not taken to hold.
    pub(in crate::values) unvalued: &'c std::cell::Cell<Option<Unvalued>>,
    /// Whether an alternative that names `strip_null(T)` of an unsupplied
    /// T leaves its set untold. A call leaves it out of the set
    /// (GEN-3); a declaration judged with its other parameters open may
    /// yet admit it (GEN-3b, condition 5).
    pub(in crate::values) open_alternatives: bool,
}

impl Condition<'_> {
    /// Records why a comparison is not told, keeping the greater of two
    /// reasons ([`Condition::unvalued`]).
    pub(super) fn note_unvalued(&self, why: Unvalued) {
        self.unvalued.set(self.unvalued.get().max(Some(why)));
    }
}

/// [`same_type`] of two types a condition compares, noting in `of` where
/// it is not told for a constant in either that is not worked out:
/// `FBox<C>` beside `FBox<2.0>`, `C` computed by a call.
fn typed_alike(left: &Type, right: &Type, of: &Condition) -> Option<bool> {
    // ERR-9's unknown type agrees with any type for recovery. That
    // agreement cannot prove a requirement; a known mismatch still can.
    let told = match same_type(left, right) {
        Some(true) if !whole(left) || !whole(right) => None,
        // GEN-7c, TYPE-9, TYPE-16: an `atomic<U>` of the caller's is an `i64`
        // where U is, and two members of its packs can be one type.
        Some(false)
            if (names_parameter(left) || names_parameter(right))
                && identity::types_may_meet(left, right, &|at| of.program.is_type_pack(at)) =>
        {
            None
        }
        answer => answer,
    };
    let unworked_in = |ty: &Type| ty.any_part(&|_| false, &|constant| unworked(&constant.value));
    if told.is_none() && (unworked_in(left) || unworked_in(right)) {
        of.note_unvalued(Unvalued::Constant);
    }
    told
}

/// The generic parameters of a function or a struct that states a
/// `requires`, and the condition it states. `None` for one that states
/// none.
pub(in crate::values) fn required(
    program: &Program,
    owner: (usize, usize),
) -> Option<(&[GenericParameter], SourceUse)> {
    required_at(program, owner, Slot::Requires)
}

/// [`required`] as the body of `owner` is judged by it, which can be by one
/// side of an `||` at a time (GEN-7b, GEN-7c).
pub(super) fn required_of_body(
    program: &Program,
    owner: (usize, usize),
) -> Option<(&[GenericParameter], SourceUse)> {
    let parameters = condition_parameters(program, owner)?;
    let declared = &program.modules[owner.0].declarations[owner.1];
    Some((parameters, declared.stated_condition(program)?))
}

/// The generic parameters that a condition of a function or a struct can name.
pub(super) fn condition_parameters(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<&[GenericParameter]> {
    match program.modules[module].details.get(declaration)? {
        Detail::Callable(signature) => Some(&signature.generics),
        Detail::Struct(read) => Some(&read.generics),
        _ => None,
    }
}

/// Read the generic parameters and predicate of a particular condition.
pub(super) fn required_at(
    program: &Program,
    (module, declaration): (usize, usize),
    slot: Slot,
) -> Option<(&[GenericParameter], SourceUse)> {
    let parameters = condition_parameters(program, (module, declaration))?;
    let declared = &program.modules[module].declarations[declaration];
    let condition = if slot == Slot::Requires {
        declared.written_condition(program)?
    } else {
        declared.source_root(program, slot)?
    };
    Some((parameters, condition))
}

/// An option of a candidate, by its name, with its type and the value a
/// call gives it, a default included (GEN-6).
pub(in crate::values) type CandidateOption = (String, Type, ConstantValue);

/// GEN-15b, GEN-16f: inputs to a guard that may need another reading
/// if its candidate ties after ranking.
pub(in crate::values) struct GuardFacts {
    /// GEN-18 answers from the static callbacks.
    pub(in crate::values) laws: Vec<(crate::body::Site, Option<bool>)>,
    /// GEN-7c parts settled by the caller's requirements.
    pub(in crate::values) stated: Vec<StatedPart>,
    /// GEN-6 option values, including defaults.
    pub(in crate::values) options: Vec<CandidateOption>,
}

/// Whether a named operator requirement inside a quantifier holds: the
/// call, how its operands are typed on this pass, and the pack entries the
/// quantifiers around it bind (GEN-10, GEN-16). Once its types are read, the
/// last says whether they take [`one_entry_of_each`] pack of the caller's.
pub(super) type QuantifiedCall<'a> = dyn Fn(&SourceUse, &RequirementType<'_>, (&[PackEntry], &dyn Fn() -> bool)) -> Option<bool>
    + 'a;

/// EXPR-6, GEN-10a: the solver can inspect a later operand or pack
/// entry to settle the verdict even when an instance might skip it.
pub(super) fn after_unresolved(
    scope: Option<&PackScope<'_>>,
    unresolved: bool,
    evaluate: impl FnOnce() -> Option<bool>,
) -> Option<bool> {
    let Some(reads) = scope.and_then(|scope| scope.reads).filter(|_| unresolved) else {
        return evaluate();
    };
    let earlier = reads.conditional.replace(true);
    let held = evaluate();
    reads.conditional.set(earlier);
    held
}

/// What the place a `requires` is tested at says of it, beyond the
/// generic arguments ([`requires_holds`]).
pub(super) struct Told<'t> {
    /// Where the parts of the condition that are read are recorded (GEN-10a).
    pub(super) reads: Option<&'t PredicateReads>,
    /// GEN-10h: try a selected field against its universal predicate.
    pub(super) field: Option<(&'t TokenSite, &'t Type)>,
    /// GEN-7c: the parts of the condition the caller's `requires` settles.
    pub(super) stated: &'t [StatedPart],
    /// GEN-7c.2: the quantifiers known for the entries of a pack of the caller's.
    pub(super) stated_entries: &'t [stated::StatedEntry],
    /// GEN-7c: answers for unresolved reflected predicates in a trial.
    pub(super) deferred: &'t [PredicateAnswer],
    /// GEN-10a: trial entries visible only to types(), without placing keys.
    pub(super) reflected_views: &'t [hir::TypePackArgument],
    /// GEN-7c: the stated type of each forwarded value by callee slot.
    pub(super) value_types: &'t [(usize, Type)],
    /// GEN-7c: whether the proof used any of those types.
    pub(super) used_value_type: Option<&'t Cell<bool>>,
    /// The options of a candidate that are no generic parameters of it,
    /// each with its type and the value the call gives it (GEN-6).
    pub(super) options: &'t [CandidateOption],
    /// What a constant written in the condition comes to as a value of
    /// the type given (`crate::constant`), read where the declaration
    /// is written. `None` where it is no constant read so.
    pub(super) constant: &'t dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue>,
    /// See [`Condition::compares`], given every generic argument.
    pub(super) compares: &'t ComparedOperands<'t>,
    /// Whether a named operator requirement holds (GEN-16). `None`
    /// when it cannot be told.
    pub(super) callable: &'t dyn Fn(&SourceUse) -> Option<bool>,
    /// Read a requirement using this iteration's bound type or key.
    pub(super) quantified: &'t QuantifiedCall<'t>,
    /// See [`Condition::field_category`].
    pub(super) field_category: &'t dyn Fn(&Type, Categories) -> Option<bool>,
    /// See [`Condition::unvalued`].
    pub(super) unvalued: &'t std::cell::Cell<Option<Unvalued>>,
    /// See [`Condition::open_alternatives`].
    pub(super) open_alternatives: bool,
    /// The types each pack parameter takes at the call (GEN-10).
    pub(super) type_packs: &'t [hir::TypePackArgument],
    /// GEN-10a: ordered types for views and expansions whose keys remain symbolic.
    pub(super) named_types: &'t [hir::TypePackArgument],
    /// See [`PackScope::caller_pack`].
    pub(super) caller_pack: &'t CallerPack<'t>,
    /// A failed pack member lookup while judging this condition.
    pub(super) member_fault:
        Option<&'t std::cell::RefCell<Option<super::super::dependent_packs::MemberFault>>>,
    /// A nested admission fault whose answer the current subtree still needs.
    pub(super) nested_member: Option<&'t Cell<Option<Unjudged>>>,
}

/// GEN-13b: the generic parameters that the queries `type(e)` in `node` read.
pub(in crate::values) fn queried_values(program: &Program, node: &SourceUse) -> Vec<Location> {
    (node.operations())
        .filter(SourceUse::type_query_operand)
        .flat_map(|query| query.generic_reads(program).collect::<Vec<_>>())
        .collect()
}

/// GEN-13b: `generics` with no value in the slots to which `value_types` gives
/// an unknown type.
pub(super) fn with_open_values<'g>(
    generics: &'g [Argument],
    value_types: &[(usize, Type)],
) -> Cow<'g, [Argument]> {
    let mut opened = Cow::Borrowed(generics);
    for (slot, _) in (value_types.iter()).filter(|(_, ty)| ty.is_untold()) {
        if *slot < generics.len() {
            opened.to_mut()[*slot] = Argument::Constant(unsaid());
        }
    }
    opened
}

/// GEN-3, GEN-13b: the generic arguments as each part of a condition reads them.
/// A value whose type is not known stays for what compares it. A part that asks
/// for that type, `Held<type(n)>`, would take it from the value, and reads none.
pub(super) struct AskedArguments<'a> {
    program: &'a Program,
    given: Vec<(Location, &'a Argument)>,
    opened: Vec<(Location, &'a Argument)>,
}

impl<'a> AskedArguments<'a> {
    /// `opened` is what [`with_open_values`] makes of `generics`, the arguments
    /// of the parameters declared at `own`.
    pub(super) fn new(
        program: &'a Program,
        own: &[Location],
        (generics, opened): (&'a [Argument], &'a [Argument]),
    ) -> Self {
        let by_place = |arguments: &'a [Argument]| own.iter().copied().zip(arguments).collect();
        Self {
            program,
            given: by_place(generics),
            opened: by_place(opened),
        }
    }

    /// The arguments for a reading of `nodes` together.
    pub(super) fn of(&self, nodes: &[&SourceUse]) -> &[(Location, &'a Argument)] {
        let open: Vec<_> = (self.given.iter().zip(&self.opened))
            .filter(|((_, given), (_, opened))| !std::ptr::eq(*given, *opened) && given != opened)
            .map(|((at, _), _)| *at)
            .collect();
        let asks = |node: &&SourceUse| {
            (queried_values(self.program, node).iter()).any(|at| open.contains(at))
        };
        if !open.is_empty() && nodes.iter().any(asks) {
            &self.opened
        } else {
            &self.given
        }
    }
}

/// Whether `condition`, the `requires` of `declaration` of `module`,
/// holds with `generics` for the declaration's generic parameters
/// (GEN-3). `None` when it cannot be told: a generic argument is not
/// known, or names a generic parameter of the declaration it is
/// written in, which is no one type.
pub(super) fn requires_holds(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    condition: &SourceUse,
    place: &Told,
) -> Option<bool> {
    let target = (module, declaration);
    // GEN-45: an order condition can stand where there is no `requires`.
    let parameters = condition_parameters(program, target)?;
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    // GEN-10d: a struct's application writes its pack's types among the
    // other arguments.
    let slotted = match declared_in.details.get(declaration) {
        Some(Detail::Struct(read)) if place.type_packs.is_empty() => read.slotted(generics),
        _ => Cow::Borrowed(generics),
    };
    let generics = slotted.as_ref();
    // The generic value parameter of the declaration named `name`, by
    // its position.
    let option = |name: &str| {
        parameters.iter().position(|generic| {
            matches!(generic.kind, GenericKind::Value(_)) && generic.name == name
        })
    };
    // GEN-3: the value it has is the constant the generic arguments give
    // it, a default included.
    let given = |name: &str| place.options.iter().find(|(option, _, _)| option == name);
    let value_of = |name: &str| -> Option<ConstantValue> {
        if let Some((_, _, value)) = given(name) {
            return Some(value.clone());
        }
        match generics.get(option(name)?)? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    };
    let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
    let opened = with_open_values(generics, place.value_types);
    let asked = AskedArguments::new(program, &own, (generics, &opened));
    let value_type = |query: &SourceUse| {
        let parameter = queried_parameter(program, query)?;
        let index = parameters
            .iter()
            .position(|generic| generic.at == parameter)?;
        let ty = place
            .value_types
            .iter()
            .find_map(|(slot, ty)| (*slot == index).then(|| (*ty).clone()))?;
        if let Some(used) = place.used_value_type {
            used.set(true);
        }
        Some(ty)
    };
    // A type of the caller's is no one type here ([`identity`]).
    let told = |ty: Type| (whole(&ty) && !names_parameter(&ty)).then_some(ty);
    let type_of = |name: &str| -> Option<Type> {
        let index = parameters.iter().position(|generic| generic.name == name)?;
        match generics.get(index)? {
            Argument::Type(ty) => told(ty.clone()),
            Argument::Constant(_) | Argument::NoResult => None,
        }
    };
    let file = declared_in.files[declared.file].file;
    let pack = |view: &SourceUse, pack: &SourceUse| -> Option<&hir::TypePackArgument> {
        // `types` here is the language's pack view. A resolved name
        // belongs to a different declaration.
        if program.binding_of(view.owner, view.used).is_some() {
            return None;
        }
        let Binding::Local { at, .. } = program.binding_of(pack.owner, pack.used)? else {
            return None;
        };
        let parameter = parameters.iter().position(|generic| generic.at == *at)?;
        if view.bare_name() == Some("types")
            && let Some(types) = place
                .named_types
                .iter()
                .find(|pack| pack.parameter == parameter)
        {
            return Some(types);
        }
        // GEN-17: types can already visit the fixed inputs before the
        // caller supplies the suffix. Key placement still needs the instance.
        place
            .type_packs
            .iter()
            .find(|pack| pack.parameter == parameter)
            .filter(|pack| {
                view.bare_name() == Some("types")
                    || pack.forwarded_from.is_none()
                    || pack.holds_its_source()
            })
    };
    let takes_names = |pack: &hir::TypePackArgument| {
        let Some(Detail::Callable(signature)) = declared_in.details.get(declaration) else {
            return false;
        };
        pack_keys::takes_names(signature, parameters[pack.parameter].at)
    };
    let pack_types = super::super::dependent_packs::PackTypes::with_sequences(
        parameters,
        place.type_packs,
        place.named_types,
    );
    let projected = |node: &SourceUse, keys: &[ConstraintKey<'_>]| -> Option<Type> {
        let read = program.written_of(node.owner, node.used)?;
        // GEN-10b, GEN-15a: inside a quantifier, keep a bare value
        // parameter on the constant comparison path. Its written name
        // alone is not a symbolic type.
        if !keys.is_empty()
            && let Type::Parameter { at, .. } = &read.ty
            && parameters
                .iter()
                .any(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Value(_)))
        {
            return None;
        }
        // GEN-7c, GEN-17b: retain the quantified key of a whole
        // forwarded pack. Its trial position need not be its name.
        if let Type::PackMember {
            pack,
            key,
            by_position: false,
            sequence: None,
            ..
        } = &read.ty
            && let ConstantValue::Parameter { at, .. } = key.value
            && let Some(bound) = keys.iter().find(|bound| bound.at == at)
            && let Some(named) = bound.named
            && let Some((_, given)) = pack_types.bindings().iter().find(|(own, _)| own == pack)
            && let Some(source) = named.whole_source(given)
        {
            return Some(pack_predicates::quantified_type(
                (bound.name, at),
                Some(source),
            ));
        }
        // GEN-7c, GEN-17b: a representative key of a forwarded pack
        // cannot select a concrete input of a different pack. Its absence
        // there would not establish a missing key either.
        if !keys.is_empty()
            && read.ty.any_part(
                &|part| {
                    let Type::PackMember { pack, key, .. } = part else {
                        return false;
                    };
                    keys.iter().any(|bound| {
                        !bound.exact
                            && bound
                                .entry
                                .as_ref()
                                .is_some_and(|entry| entry.pack != *pack)
                            && key.value.names_one_of(&[bound.at])
                    }) && pack_types
                        .bindings()
                        .iter()
                        .any(|(at, given)| at == pack && pack_keys::exact(given))
                },
                &|_| false,
            )
        {
            return None;
        }
        let mut map = asked.of(&[node]).to_vec();
        map.extend(keys.iter().map(|key| (key.at, &key.argument)));
        // GEN-10: tuple operands expand captures even without an indexed
        // PackMember; a pack's ordinary generic slot is deliberately unknown.
        match pack_types.project(&read.ty, &map) {
            Ok(ty) => Some(ty),
            Err(fault) => {
                if let Some(target) = place.member_fault {
                    target.borrow_mut().get_or_insert(fault);
                }
                None
            }
        }
    };
    // GEN-10: a known outer shape can rule out a quantified entry
    // without resolving every nested generic. same_type keeps a
    // possible match unknown; this check never contributes a binding.
    let keyed_type = |node: &SourceUse, keys: &[ConstraintKey<'_>]| {
        // GEN-3d: an unresolved strip_null(T) supplies no concrete type.
        let ty = strip_null(projected(node, keys)?)?;
        if keys.is_empty() {
            told(placed(ty, &own))
        } else {
            Some(ty)
        }
    };
    let symbolic = |node: &SourceUse, keys: &[ConstraintKey<'_>]| {
        let read = &program.written_of(node.owner, node.used)?.ty;
        // GEN-3d, GEN-7c: keep strip_null(U) when the caller supplies U,
        // including through a pack member selected by a quantifier's key.
        identity::supplied(read, parameters, (generics, place.type_packs))
            .then(|| projected(node, keys))?
            .and_then(|ty| without_strip_null(ty, true))
            .filter(identity::symbolic)
    };
    let written = |node: &SourceUse| keyed_type(node, &[]);
    let named = |name: &SourceUse| named_subject(program, name);
    let callable = |call: &SourceUse, keys: &[ConstraintKey<'_>]| {
        // GEN-10, GEN-16: a pack expands in `Packed<E, ...Ts, A>` too.
        // One that names a parameter of the caller is read there.
        let read = std::cell::RefCell::new(Vec::new());
        // GEN-10a, GEN-17: the key that a pass has for an entry of a pack that
        // is passed on is not the key of each. A type that holds it, `Tag<k>`,
        // is another type for each entry, so it is not read as that of one.
        let inexact: Vec<_> = (keys.iter().filter(|key| !key.exact))
            .map(|key| key.at)
            .collect();
        let written = |operand: &SourceUse| {
            let as_written = program.written_of(operand.owner, operand.used)?;
            if pack_keys::holds_key(&as_written.ty, &inexact) {
                return None;
            }
            let ty = placed(keyed_type(operand, keys)?, &own);
            read.borrow_mut().push(as_written.ty.clone());
            whole(&ty).then_some(ty)
        };
        let entries: Vec<PackEntry> = keys.iter().filter_map(|key| key.entry.clone()).collect();
        let one_of_each =
            || one_entry_of_each(&read.borrow(), keys, (parameters, place.type_packs));
        (place.quantified)(call, &written, (&entries, &one_of_each))
    };
    // A constant the condition compares an option with is a value of
    // the option's type (EXPR-5), its generic parameters in place.
    let constant = |node: &SourceUse, name: &str| -> Option<ConstantValue> {
        if let Some((_, ty, _)) = given(name) {
            return (place.constant)(node, Some(ty));
        }
        let ty = match &parameters[option(name)?].kind {
            GenericKind::Value(ty) => placed(substitute_within(ty, &map), &own),
            _ => return None,
        };
        (place.constant)(node, Some(&ty))
    };
    let compares = |operator: BinaryOperator,
                    (left, right): (&SourceUse, &SourceUse),
                    keys: &[(Location, &Argument)]| {
        let given = [asked.of(&[left, right]), keys].concat();
        (place.compares)(operator, (left, right), &given)
    };
    let caller_type = |node: &SourceUse| {
        (node.named_type())
            .then(|| node.name())
            .flatten()
            .and_then(|name| {
                parameters
                    .iter()
                    .position(|generic| generic.name == name.text.as_ref())
            })
            .and_then(|index| generics.get(index))
            .and_then(|argument| match argument {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .or_else(|| {
                let read = program.written_of(node.owner, node.used)?;
                pack_types.project(&read.ty, asked.of(&[node])).ok()
            })
    };
    // GEN-7c: a few forms are read by every instance. Any other condition is
    // read below, all of it.
    let packs = (pack_types.bindings(), &pack as &_);
    if place.field.is_none()
        && let Some(held) = listed_keys::listed(program, condition, place.stated, packs, &map)
    {
        return held;
    }
    // Any other is read for each length the caller's packs can have.
    let signature = match declared_in.details.get(declaration) {
        Some(Detail::Callable(signature)) => Some(signature),
        _ => None,
    };
    let slots = (parameters, generics);
    let judge = |place: &Told| requires_holds(program, target, generics, condition, place);
    if let Some(held) = pack_instances::judged(program, condition, slots, signature, place, &judge)
    {
        return held;
    }
    let of = Condition {
        program,
        stated: &[],
        value_of: &value_of,
        constant: &constant,
        compares: &compares,
        type_of: &type_of,
        declared: &|name| match given(name) {
            Some((_, ty, _)) => told(ty.clone()),
            None => declared_value_type(program, &parameters[option(name)?], &map),
        },
        annotation: &written,
        callable: place.callable,
        field_category: place.field_category,
        caller_type: &caller_type,
        unvalued: place.unvalued,
        open_alternatives: place.open_alternatives,
    };
    let scope = PackScope {
        reads: place.reads,
        file,
        pack: &pack,
        suffixes: place.reflected_views,
        annotation: &keyed_type,
        symbolic: &symbolic,
        stated: place.stated,
        stated_entries: place.stated_entries,
        deferred: place.deferred,
        callable: &callable,
        constant: place.constant,
        caller_pack: place.caller_pack,
        takes_names: &takes_names,
        named: &named,
        value_type: &value_type,
        nested_member: place.nested_member,
    };
    if let Some(field) = place.field {
        type_pass(condition, &of, &scope, &[], field, None)
    } else {
        holds_with_packs(condition, &of, Some(&scope), &[])
    }
}

/// What a requirement's GEN-18 predicate, by its site, says of the
/// function a call gives: `None` where that is not known.
pub(in crate::values) type LawAnswer = PredicateAnswer;

/// Apply each choice to every site asking the same predicate (GEN-3).
pub(super) fn answered(
    favourable: &[PredicateAnswer],
    sites: &[Vec<crate::body::Site>],
    chosen: &[Option<bool>],
) -> Vec<PredicateAnswer> {
    let mut answers = favourable.to_vec();
    for (sites, choice) in sites.iter().zip(chosen) {
        for (_, answer) in answers.iter_mut().filter(|(site, _)| sites.contains(site)) {
            *answer = choice.or(*answer);
        }
    }
    answers
}

/// Why a condition is not told for want of a law (GEN-18b).
pub(super) const LAW_UNKNOWN: &str = "the function's declared law is not known for this call";

/// Whether a law the condition asks is not known for the function given.
pub(super) fn law_unknown(laws: &[LawAnswer]) -> bool {
    laws.iter().any(|(_, answer)| answer.is_none())
}

/// GEN-18 conditions 2 to 4, FN-19b condition 4: the rejection of `call`, in
/// the body of an instance that `functions` were given to, where it calls one
/// of them with a function whose law its `requires` asks and does not hold.
/// The body that names its parameter `f` knows nothing of that `requires`
/// (FN-17e), so `f(plus, ...args)` is judged where `f` is known.
pub(in crate::values) fn given_law_unmet<'a>(
    program: &Program,
    call: &Expr,
    mut functions: impl Iterator<Item = &'a Callee>,
    test_candidates: Option<crate::TestCandidateScope>,
) -> Option<Diagnostic> {
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                ..
            },
        arguments,
        ..
    } = &call.kind
    else {
        return None;
    };
    let target = (*module, *declaration);
    let unit = &program.modules[target.0];
    let item = &unit.declarations[target.1];
    let given = functions.any(|function| function.declaration() == Some(target));
    if !given || item.requirement(program).is_none() {
        return None;
    }
    let readers = super::super::tables::BareReaders::new(program, unit);
    // What the reading itself reports has been told where `f` was given.
    let mut unread = Diagnostics::new();
    let scope =
        test_candidates.or_else(|| crate::TestCandidateScope::of(program, unit, item.test_only));
    let mut typer = readers.scoped_reader(item, scope, &mut unread);
    let laws = typer.function_laws(target, arguments);
    if laws.is_empty() {
        return None;
    }
    let (condition, held, _) =
        typer.requires_told_with_laws(target, generics, type_packs, None, &laws)?;
    (held == Some(false)).then(|| unmet(program, target, call.at, &condition))
}

/// Whether a candidate's condition holds at a call. `None` when it
/// cannot be told: the condition is of a form this pass does not read,
/// an option's value is no constant, or a type in it is not known.
///
/// GEN-6: a candidate compares "the option with constants: `requires
/// zero == .error`, `requires zero in {.ieee, .nan}`". GEN-3: a
/// condition "may use type/category membership, equalities": of a
/// generic parameter, `T == i64` or `T in {i64, f64}`. GEN-15:
/// "negation binds before conjunction, which binds before disjunction".
pub(in crate::values) fn holds(node: &SourceUse, of: &Condition) -> Option<bool> {
    holds_with_packs(node, of, None, &[])
}

/// A compile-time key bound by a GEN-17 quantifier.
#[derive(Clone)]
pub(super) struct ConstraintKey<'a> {
    /// The name as the condition writes it.
    pub(super) name: &'a str,
    /// Where the quantifier declares it.
    pub(super) at: Location,
    /// The key, or the type, it stands for on this pass.
    pub(super) argument: Argument,
    /// GEN-10: the pack entry the name is bound to on a pass over `types(Ps)`.
    pub(super) entry: Option<PackEntry>,
    /// Whether this pass uses a concrete pack key.
    pub(super) exact: bool,
    /// Where it stands for each name in a named pack of the caller's.
    pub(super) named: Option<pack_keys::NameKey>,
}

/// GEN-10, GEN-17: whether `read`, the types of a requirement as it is written
/// inside the quantifiers of `keys`, take one entry at most of each pack that
/// the caller passes on. A pack's marker stands for any entry of it: two passes
/// over it, or a pass and `Ts[0]`, read alike but do not take the same one.
fn one_entry_of_each(
    read: &[Type],
    keys: &[ConstraintKey<'_>],
    (parameters, packs): (&[GenericParameter], &[hir::TypePackArgument]),
) -> bool {
    let given = |at: Location| {
        let of = |pack: &&hir::TypePackArgument| {
            (parameters.get(pack.parameter)).is_some_and(|parameter| parameter.at == at)
        };
        packs.iter().find(of)
    };
    // `Ts[k]` of `each k in arg_keys(Ps)` is the entry of that pass only where
    // the two packs are laid out alike.
    let of_pass = |pack: Location, key: &ConstraintKey<'_>| {
        key.entry.as_ref().is_some_and(|entry| {
            let alike = |one: &hir::TypePackArgument, other: &hir::TypePackArgument| {
                one.types == other.types && one.keys == other.keys
            };
            entry.pack == pack
                || (given(entry.pack).zip(given(pack)))
                    .is_some_and(|(one, other)| alike(one, other))
        })
    };
    let passes = std::cell::RefCell::new(vec![false; keys.len()]);
    let others = std::cell::Cell::new(0);
    for ty in read {
        ty.any_part(
            &|part| {
                match part {
                    Type::Parameter { at, .. } => {
                        if let Some(index) = keys.iter().position(|key| key.at == *at) {
                            passes.borrow_mut()[index] = true;
                        }
                    }
                    Type::PackMember { pack, key, .. } => {
                        let pass = match &key.value {
                            ConstantValue::Parameter { at, .. } => {
                                keys.iter().position(|key| key.at == *at)
                            }
                            _ => None,
                        };
                        if let Some(index) = pass {
                            passes.borrow_mut()[index] = true;
                        }
                        if pass.is_none_or(|index| !of_pass(*pack, &keys[index]))
                            && given(*pack).is_none_or(|pack| !pack_keys::exact(pack))
                        {
                            others.set(others.get() + 1);
                        }
                    }
                    _ => {}
                }
                false
            },
            &|constant| {
                for (index, key) in keys.iter().enumerate() {
                    if constant.value.names_one_of(&[key.at]) {
                        passes.borrow_mut()[index] = true;
                    }
                }
                false
            },
        );
    }
    // The pack that each takes its entry from: `None` where that is not known.
    let mut sources = vec![None; others.get()];
    for (key, _) in keys
        .iter()
        .zip(passes.into_inner())
        .filter(|(_, used)| *used)
    {
        let marker = key.entry.as_ref().and_then(|entry| {
            let pack = given(entry.pack)?;
            Some(pack.element_source(pack.types.get(entry.position)?).0)
        });
        match (marker, &key.argument) {
            (Some(Some(source)), _) => sources.push(Some(source)),
            // The pass is over a type that the call writes.
            (Some(None), _) => {}
            (None, Argument::Type(ty)) if !names_parameter(ty) => {}
            (None, _) => sources.push(None),
        }
    }
    sources.len() < 2
        || sources
            .iter()
            .enumerate()
            .all(|(index, source)| source.is_some() && !sources[..index].contains(source))
}

impl ConstraintKey<'_> {
    /// The constant it stands for; `None` where it stands for a type.
    pub(super) fn value(&self) -> Option<&ConstantValue> {
        match &self.argument {
            Argument::Constant(constant) => Some(&constant.value),
            Argument::Type(_) | Argument::NoResult => None,
        }
    }
}

/// GEN-17: the innermost quantifier binding of an operand.
pub(super) fn constraint_key<'a, 'b>(
    operand: &SourceUse,
    keys: &'a [ConstraintKey<'b>],
) -> Option<&'a ConstraintKey<'b>> {
    let name = operand.bare_name()?;
    keys.iter().rev().find(|key| key.name == name)
}

/// GEN-17: read a quantifier key, a generic value, or a written constant.
pub(super) fn constraint_constant(
    operand: &SourceUse,
    bound: Option<&ConstraintKey<'_>>,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
) -> Option<ConstantValue> {
    bound
        .and_then(ConstraintKey::value)
        .cloned()
        .or_else(|| operand.bare_name().and_then(|name| (of.value_of)(name)))
        .or_else(|| (scope?.constant)(operand, None))
}

/// The types that a pack view, `types(Ts)` or `arg_keys(Ts)`, ranges over at
/// the call: given the view and the pack, both as written (GEN-10).
pub(super) type PackView<'a> =
    dyn Fn(&SourceUse, &SourceUse) -> Option<&'a hir::TypePackArgument> + 'a;
/// The type an operand means with these quantifier keys in place.
pub(super) type KeyedType<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<Type> + 'a;
/// Whether a named operator requirement holds with these quantifier keys in
/// place (GEN-16).
pub(super) type KeyedCall<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<bool> + 'a;
/// What the caller states of its own type pack, by the site that declares it.
pub(super) type CallerPack<'a> = dyn Fn(Location) -> StatedPack + 'a;
/// What a written constant comes to, as a value of the type where one is given.
pub(super) type ScopedConstant<'a> =
    dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue> + 'a;

/// The known packs and written types of a declaration being specialized.
pub(super) struct PackScope<'a> {
    /// See [`Told::reads`].
    pub(super) reads: Option<&'a PredicateReads>,
    /// The file the condition is written in.
    pub(super) file: FileId,
    /// The types of a pack of this declaration.
    pub(super) pack: &'a PackView<'a>,
    /// GEN-17: possible suffixes following fixed reflected inputs.
    pub(super) suffixes: &'a [hir::TypePackArgument],
    /// A written type, this declaration's generic arguments in place.
    pub(super) annotation: &'a KeyedType<'a>,
    /// A written type that names a generic parameter of the caller.
    pub(super) symbolic: &'a KeyedType<'a>,
    /// See [`Told::stated`].
    pub(super) stated: &'a [StatedPart],
    /// See [`Told::stated_entries`].
    pub(super) stated_entries: &'a [stated::StatedEntry],
    /// GEN-7c: answers for unresolved reflected predicates in a trial.
    pub(super) deferred: &'a [PredicateAnswer],
    /// Whether a requirement inside a quantifier holds.
    pub(super) callable: &'a KeyedCall<'a>,
    /// See [`Told::constant`].
    pub(super) constant: &'a ScopedConstant<'a>,
    /// What the caller says of a type pack of its own.
    pub(super) caller_pack: &'a CallerPack<'a>,
    /// Whether an entry of a pack of this declaration may be under a name.
    pub(super) takes_names: &'a dyn Fn(&hir::TypePackArgument) -> bool,
    /// The type a name written in the condition declares, a struct
    /// that takes no generic argument (GEN-10's `field_types(Row)`).
    pub(super) named: &'a dyn Fn(&SourceUse) -> Option<Type>,
    /// GEN-7c: read a forwarded value's type using the caller's trial.
    pub(super) value_type: &'a dyn Fn(&SourceUse) -> Option<Type>,
    /// See [`Told::nested_member`].
    pub(super) nested_member: Option<&'a Cell<Option<Unjudged>>>,
}

/// GEN-13: the specialized type of a marked slot in a trial.
pub(in crate::values) fn declared_value_type(
    program: &Program,
    parameter: &GenericParameter,
    given: &[(Location, &Argument)],
) -> Option<Type> {
    let GenericKind::Value(ty) = &parameter.kind else {
        return None;
    };
    let ty = program.specialize_type(ty, given);
    (whole(&ty) && !names_parameter(&ty)).then_some(ty)
}

/// GEN-13: a value parameter's type can be known before its value.
fn queried_type(
    operand: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
) -> Option<Type> {
    scope
        .and_then(|scope| (scope.value_type)(operand))
        .or_else(|| {
            // GEN-13b: the type it is declared with, or else that of the
            // value the call gives it, a list or a tuple included. A
            // parameter of the caller has first to fit (GEN-7c).
            let name = queried_option(operand)?;
            let value = (of.value_of)(&name)?;
            let given = matches!(value, ConstantValue::Named { .. }) || known_constant(&value);
            (given.then(|| (of.declared)(&name)).flatten())
                .or_else(|| crate::constant::given_type(of.program, &value))
        })
}

/// GEN-3, GEN-13: whether the type `left` writes or describes is in one
/// of the categories `category` holds.
fn category_membership(
    left: &SourceUse,
    category: Categories,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    // The option is the lone name; the read pass has checked that it
    // names one.
    fn option(operand: &SourceUse) -> Option<&str> {
        operand.named_type().then(|| operand.bare_name()).flatten()
    }
    // GEN-13: `type(e)` is a `Type`: the category is held by
    // the type it describes, and told only where that is
    // resolved. An unevaluated query is not told.
    if left.type_query_operand() {
        let ty = queried_type(left, of, scope).or_else(|| match (scope?.constant)(left, None)? {
            ConstantValue::Type(ty) => Some(*ty),
            _ => None,
        });
        return category_holds(of.program, &ty?, category);
    }
    if option(left).and_then(|name| (of.value_of)(name)).is_some()
        || (!left.named_type()
            && !left.source_type()
            && scope.is_some_and(|scope| (scope.constant)(left, None).is_some()))
    {
        return Some(false);
    }
    let ty = option(left)
        .and_then(|name| {
            keys.iter()
                .rev()
                .find(|key| key.name == name)
                .and_then(|key| match &key.argument {
                    Argument::Type(ty) => Some(ty.clone()),
                    _ => None,
                })
        })
        .or_else(|| option(left).and_then(|name| (of.type_of)(name)))
        .or_else(|| (scope?.annotation)(left, keys));
    if let Some(ty) = ty
        && let Some(held) = category_holds(of.program, &ty, category)
    {
        return Some(held);
    }
    let raw = (of.caller_type)(left)?;
    category_holds(of.program, &raw, category).or_else(|| (of.field_category)(&raw, category))
}

/// GEN-3, GEN-7c: `node`, which asks whether `left` is in any of `categories`,
/// with what the caller's `requires` settles of each membership in it. One
/// that holds settles the whole. One that fails leaves the others, still
/// asked together.
fn category_disjunction_holds(
    node: &SourceUse,
    (left, categories): (&SourceUse, Categories),
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let mut terms = vec![node.condition_term()];
    let mut open: Option<Categories> = None;
    let mut fails = false;
    while let Some(term) = terms.pop() {
        match stated_in(&term, of, scope) {
            Some(true) => return Some(true),
            Some(false) => fails = true,
            None if term.predicate() == Some(Predicate::Or) => {
                terms.extend(term.parts().map(|side| side.condition_term()));
            }
            None => {
                let (_, category) = term.predicate_pair()?;
                let category = Categories::written(&category);
                open = Some(open.map_or(category, |open| open.union(category)));
            }
        }
    }
    let within = |categories| category_membership(left, categories, of, scope, keys);
    match open {
        None => Some(false),
        Some(open) => within(categories).or_else(|| within(open).filter(|_| fails)),
    }
}

/// What the caller's `requires` settles of `node` (GEN-7b, GEN-7c).
fn stated_in(node: &SourceUse, of: &Condition, scope: Option<&PackScope<'_>>) -> Option<bool> {
    stated_answer(of.stated, node.site()).or_else(|| stated_answer(scope?.stated, node.site()))
}

/// The verdict for a condition with any resolved type packs in scope.
pub(super) fn holds_with_packs(
    node: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let judge = || {
        holds_subtree(node, of, scope, keys).or_else(|| {
            let deferred = scope?.deferred;
            if deferred.is_empty() {
                return None;
            }
            let term = node.condition_term();
            let answer = deferred
                .iter()
                .find(|(at, _)| *at == term.site())
                .and_then(|(_, answer)| *answer)?;
            // GEN-10a: a true any or a false each needs a witness.
            if let Some(mode) = term.quantifier()
                && (mode == CollectionMode::Any) == answer
            {
                return type_pass::reflected_witness(&term, of, scope?, keys)
                    .filter(|held| *held == answer);
            }
            Some(answer)
        })
    };
    let Some(member) = scope.and_then(|scope| scope.nested_member) else {
        return judge();
    };
    // Preserve a sibling's fault, but keep this subtree's fault only
    // while its own answer is still needed (GEN-15, GEN-17b.5).
    let earlier = member.take();
    let held = judge();
    let nested = member.take();
    member.set(earlier.or(nested.filter(|_| held.is_none())));
    held
}

fn holds_subtree(
    node: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let node = &node.condition_term();
    let settled = stated_in(node, of, scope);
    if settled.is_some() {
        return settled;
    }
    // GEN-10a: only this pass knows which side the bound entry
    // selects. Record leaves so a skipped subtree contributes no read.
    if let Some(scope) = scope
        && let Some(reads) = scope.reads
        && node.quantifier().is_none()
        && !matches!(
            node.predicate(),
            Some(Predicate::And | Predicate::Or | Predicate::Not)
        )
    {
        reads.record(node, keys);
    }
    match node.predicate() {
        Some(Predicate::Not) => requirement_connective(Predicate::Not, |slot| {
            node.operand(slot)
                .map(|operand| holds_with_packs(&operand, of, scope, keys))
        }),
        None if node.quantifier().is_some() => each_holds(node, of, scope?, keys),
        None if matches!(node.term(), Term::Ref(_)) => {
            let name = node.name()?;
            match (of.value_of)(name.text.as_ref()) {
                Some(ConstantValue::Bool(value)) => Some(value),
                value => {
                    of.note_unvalued(match value {
                        Some(value) if unworked(&value) => Unvalued::Constant,
                        _ => Unvalued::Option,
                    });
                    None
                }
            }
        }
        // GEN-16: a named operator requirement.
        Some(Predicate::Call) => (of.callable)(node).or_else(|| {
            if keys.is_empty() {
                return None;
            }
            (scope?.callable)(node, keys)
        }),
        Some(Predicate::And | Predicate::Or) => {
            // GEN-3: `T in struct || T in abstract struct` asks whether T
            // is in either category, which a struct of either kind known
            // only as that answers where neither side alone is told.
            if let Some((left, categories)) = category_disjunction(node) {
                // GEN-2d: the shortcut reads the shared operand once.
                if let Some(reads) = scope.and_then(|scope| scope.reads) {
                    reads.record(&left, keys);
                }
                return category_disjunction_holds(node, (&left, categories), of, scope, keys);
            }
            // Recovery can leave either side missing. The first written
            // operand can still settle the connective on its own.
            let mut sides = [Operand::Left, Operand::Right]
                .into_iter()
                .filter_map(|slot| node.operand(slot));
            // EXPR-6: an unresolved first operand makes reads on the
            // second conditional even if it settles the whole predicate.
            let mut unresolved = false;
            requirement_connective(node.predicate()?, |_| {
                let operand = sides.next()?;
                let held = after_unresolved(scope, unresolved, || {
                    holds_with_packs(&operand, of, scope, keys)
                });
                unresolved = held.is_none();
                Some(held)
            })
        }
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            // EXPR-1: grouping an operand changes nothing it names.
            let (left, right) = node.predicate_pair()?;
            let (ref left, ref right) = (left.ungrouped(), right.ungrouped());
            // The option is the lone name; the read pass has checked
            // that it names one.
            let option = SourceUse::bare_name;
            // GEN-3: two operands of which one is computed, `n + 1 == 3`.
            let compares = |operator: BinaryOperator, left: &SourceUse, right: &SourceUse| {
                let keys: Vec<_> = keys.iter().map(|key| (key.at, &key.argument)).collect();
                (of.compares)(operator, (left, right), &keys)
            };
            let equal =
                |left: &SourceUse, right: &SourceUse| compares(BinaryOperator::Equal, left, right);
            // OPS-12: a `!=` is asked for itself, as a program can declare a
            // `ne_` that is no complement of its `==`.
            let related = || {
                let operator = match node.predicate() {
                    Some(Predicate::NotEqual) => BinaryOperator::NotEqual,
                    _ => BinaryOperator::Equal,
                };
                compares(operator, left, right)
            };
            let within = node.predicate() == Some(Predicate::Membership);
            if within && right.category_operand() {
                return category_membership(left, Categories::written(right), of, scope, keys);
            }
            let key =
                |operand: &SourceUse| constraint_key(operand, keys).and_then(ConstraintKey::value);
            let constant = |operand: &SourceUse| {
                constraint_constant(operand, constraint_key(operand, keys), of, scope)
            };
            if let Some(held) =
                pack_keys::name_relation(of.program, node, (left, right), keys, &constant)
            {
                return held;
            }
            if within
                && let Some((view, pack)) = pack_view(right.clone())
                && view.bare_name() == Some("arg_keys")
            {
                let scope = scope?;
                let left_key = constant(left)?;
                if !matches!(left_key, ConstantValue::Str(_) | ConstantValue::Int(_)) {
                    return None;
                }
                let at = pack_keys::declared_at(of.program, &pack)?;
                let pack = (scope.pack)(&view, &pack)?;
                return pack_keys::asked_key(
                    (of.program, scope),
                    (at, pack),
                    (&left_key, constraint_key(left, keys)),
                );
            }
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                let wanted = node.predicate() == Some(Predicate::Equal);
                if let Some((known, operand)) = key(left)
                    .map(|key| (key, right))
                    .or_else(|| key(right).map(|key| (key, left)))
                {
                    // OPS-12: by the candidate that the scope selects.
                    if crate::constant::compares_in_scope(of.program, known) {
                        return related();
                    }
                    return compared(known, &constant(operand)?, of).map(|same| same == wanted);
                }
            }
            // GEN-3, GEN-17a: a key a quantifier binds is a constant, and a
            // set that holds one is a set of constants: `w in {k}`, `"a" in
            // {k, "b"}`. What is sought is then no type, though a value
            // parameter is read as the type it stands for below.
            if within && right.constraint_set() && right.parts().any(|part| key(&part).is_some()) {
                let value = constant(left)?;
                // OPS-12: by the candidate that the scope selects for `==`.
                let scoped = crate::constant::compares_in_scope(of.program, &value);
                return one_of((right.parts()).map(|part| match scoped {
                    true => equal(left, &part),
                    false => compared(&value, &constant(&part)?, of),
                }));
            }
            // TYPE-18: the type that a generic value parameter of `Type`
            // describes at the call.
            let described = |operand: &SourceUse| match (of.value_of)(option(operand)?)? {
                ConstantValue::Type(ty) => Some(*ty),
                _ => None,
            };
            let written = |operand: &SourceUse| {
                scope
                    .and_then(|scope| (scope.value_type)(operand))
                    .or_else(|| (of.annotation)(operand))
                    .or_else(|| (of.type_of)(option(operand)?))
                    .or_else(|| (scope?.annotation)(operand, keys))
                    .or_else(|| described(operand))
            };
            // `K == i64` with `const K: Type`: "Two types are equal, by
            // `==`, where they are one type" (TYPE-18).
            let described_alike = |left: &SourceUse, right: &SourceUse| {
                let (ty, other) = described(left)
                    .map(|ty| (ty, right))
                    .or_else(|| described(right).map(|ty| (ty, left)))?;
                typed_alike(&written(other)?, &ty, of)
            };
            if let Some(held) = scope.and_then(|scope| {
                // GEN-13b: a value's type can be one that the caller names.
                let value_type =
                    |operand: &SourceUse| (scope.value_type)(operand).filter(identity::symbolic);
                identity::one_type(
                    node,
                    |operand| (scope.symbolic)(operand, keys).or_else(|| value_type(operand)),
                    |left, right| same_type(left, right) == Some(true),
                )
            }) {
                return Some(held);
            }
            // GEN-3e: a struct, or one that inherits from it. A type of the
            // caller's is judged by what the caller states of it (GEN-7c).
            let of_caller = |operand: &SourceUse| {
                written(operand)
                    .or_else(|| queried_type(operand, of, scope))
                    .or_else(|| (scope?.symbolic)(operand, keys))
                    .or_else(|| {
                        (keys.is_empty())
                            .then(|| (of.caller_type)(operand))?
                            .filter(whole)
                    })
            };
            if node.predicate() == Some(Predicate::Is) {
                return stated::is_or_inherits_as_stated(
                    of.program,
                    &of_caller(left)?,
                    &of_caller(right)?,
                );
            }
            if let Some(held) = stated::stated_equality(node, of.program, &of_caller) {
                return Some(held);
            }
            // A generic parameter of the candidate: the condition is of
            // the type it stands for. `T == i64`, `T in {i64, f64}`.
            // Each is told as a constant's equality is, in three answers
            // ([`same_type`]): `FBox<X>` is not known to be `FBox<2.0>`
            // while `X` is not given.
            // GEN-13: `type(N)` of a value parameter is the ordinary type
            // of the value the call gives it, and says nothing of what
            // that value is. A declaration-time trial can supply just
            // its type (GEN-7c).
            let judged = |ty: &Type| -> Option<bool> {
                if matches!(
                    node.predicate(),
                    Some(Predicate::Equal | Predicate::NotEqual)
                ) {
                    // GEN-13b: the query can stand on the right, `str == type(N)`.
                    let right = written(right).or_else(|| queried_type(right, of, scope))?;
                    typed_alike(&right, ty, of)
                        .map(|same| same == (node.predicate() == Some(Predicate::Equal)))
                } else if within && right.constraint_set() {
                    let mut found = Some(false);
                    let mut remaining = false;
                    for member in right.parts() {
                        let same = if let Some(member) = written(&member) {
                            typed_alike(&member, ty, of)
                        } else if let Some(member) = of_caller(&member) {
                            // GEN-7b, GEN-7c: strip_null(U) may be i64 in an
                            // instance, but list<strip_null(U)> cannot be.
                            let is_pack = |at| of.program.is_type_pack(at);
                            (!identity::types_may_meet(ty, &member, &is_pack)).then_some(false)
                        } else if member.operations().any(|part| {
                            matches!(
                                part.term(),
                                Term::Apply {
                                    head: Head::Primitive(Primitive::Type(
                                        TypeConstructor::StripNull
                                    )),
                                    ..
                                }
                            )
                        }) {
                            // GEN-3d: only an unsupplied type leaves this
                            // alternative out of the set at a call.
                            if of.open_alternatives {
                                found = None;
                            }
                            continue;
                        } else {
                            None
                        };
                        remaining = true;
                        // One not told, a generic parameter of the caller,
                        // leaves the members after it to settle the set.
                        match same {
                            Some(true) => return Some(true),
                            Some(false) => {}
                            None => found = None,
                        }
                    }
                    if !remaining {
                        return None;
                    }
                    found
                } else {
                    None
                }
            };
            if let Some(ty) = option(left)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(left, of, scope))
                .or_else(|| (scope?.annotation)(left, keys))
            {
                return judged(&ty);
            }
            if (matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            )) && let Some(ty) = option(right)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(right, of, scope))
                .or_else(|| (scope?.annotation)(right, keys))
            {
                return typed_alike(&written(left)?, &ty, of)
                    .map(|same| same == (node.predicate() == Some(Predicate::Equal)));
            }
            // GEN-3: a type written with the parameters in it, `list<T>` or
            // `tuple<...Ts>`, is the one it means with the call's in place.
            if let Some(ty) = (of.annotation)(left) {
                return judged(&ty);
            }
            // What an operand that is a constant comes to as a value of
            // the option `name`'s type: the value another option has at
            // the call where it names one (GEN-3: "equalities, the
            // membership of a constant in a set of constants", of two
            // options too: `N == M`, `N in {M, 5}`), and otherwise the
            // constant it is.
            let operand = |operand: &SourceUse, name: &str| -> Option<ConstantValue> {
                option(operand)
                    .and_then(|other| (of.value_of)(other))
                    .or_else(|| (of.constant)(operand, name))
            };
            // OPS-12: `held`, the answer of the candidate that the scope
            // selects for two constants. Where it has none for one that is
            // not worked out, the condition is not taken to hold.
            let in_scope =
                |held: Option<bool>, value: &ConstantValue, other: &SourceUse, name: &str| {
                    let unvalued = || {
                        unworked(value) || operand(other, name).is_some_and(|one| unworked(&one))
                    };
                    if held.is_none() && unvalued() {
                        of.note_unvalued(Unvalued::Constant);
                    }
                    held
                };
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                // The option is the operand that has a value at the call:
                // the left where both do.
                let left_value = option(left).filter(|name| (of.value_of)(name).is_some());
                let right_value = option(right).filter(|name| (of.value_of)(name).is_some());
                let named = match (left_value, right_value) {
                    (Some(name), _) => Some((name, right)),
                    (None, Some(name)) => Some((name, left)),
                    (None, None) => None,
                };
                // The language's `==` (`ConstantValue::equals`). GEN-3:
                // "An equality of two constants there is the `==` a
                // program evaluates, and not their sameness (UNIT-13):
                // with `const k: f64`, `requires k == 0.0` holds where `k`
                // is `-0.0`." Where the value is not known, whether it
                // holds is not either.
                // OPS-12: one whose type a candidate of the program's may take
                // is compared by the one that the scope selects.
                let wanted = node.predicate() == Some(Predicate::Equal);
                if let Some((name, constant)) = named
                    && let Some(value) = (of.value_of)(name)
                {
                    if crate::constant::compares_in_scope(of.program, &value) {
                        return in_scope(related(), &value, constant, name)
                            .or_else(|| described_alike(left, right).map(|same| same == wanted));
                    }
                    if let Some(same) =
                        operand(constant, name).and_then(|other| compared(&value, &other, of))
                    {
                        return Some(same == wanted);
                    }
                }
                related().or_else(|| described_alike(left, right).map(|same| same == wanted))
            } else if within {
                if !right.constraint_set() {
                    return None;
                }
                let named = option(left).and_then(|name| Some((name, (of.value_of)(name)?)));
                // GEN-3: "the membership of a constant in a set of
                // constants": it holds where it is one of them, and does
                // not where it is known to be none. Each is told by the `==`
                // of the two (UNIT-13), as `left == member` is.
                let scoped = (named.as_ref()).is_some_and(|(_, value)| {
                    crate::constant::compares_in_scope(of.program, value)
                });
                one_of(right.parts().map(|member| {
                    if let Some((name, value)) = named.as_ref() {
                        if scoped {
                            return in_scope(equal(left, &member), value, &member, name)
                                .or_else(|| described_alike(left, &member));
                        }
                        if let Some(same) =
                            operand(&member, name).and_then(|other| compared(value, &other, of))
                        {
                            return Some(same);
                        }
                    }
                    equal(left, &member).or_else(|| described_alike(left, &member))
                }))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// GEN-13: the name `N` of a requirement operand `type(N)`, the query of
/// one name, which constrains the ordinary type of a value parameter.
pub(in crate::values) fn queried_option(operand: &SourceUse) -> Option<String> {
    Some(operand.queried_name()?.name()?.text.to_string())
}

/// GEN-7c: identify the binding a type query supplies evidence for.
pub(super) fn queried_parameter(program: &Program, query: &SourceUse) -> Option<Location> {
    let subject = query.queried_name()?;
    let Binding::Local {
        at,
        kind: LocalKind::GenericParameter,
    } = program.binding_of(subject.owner, subject.used)?
    else {
        return None;
    };
    Some(*at)
}
