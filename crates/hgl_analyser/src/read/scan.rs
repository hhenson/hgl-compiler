//! Finds written types in the core and distinguishes constructor uses.

use hgl_diagnostics::{Category, Location};
use hgl_source::Span;
use std::ops::Range;

use crate::body::terms::{
    CoreName, Head, Match, NameKey, Operand, Predicate, Primitive, Role, StaticChoice, Term,
    TypeConstructor,
};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerRole, TermId, TokenSite, Use, WrittenForm};
use crate::program::{Binding, DeclarationKind, LocalKind, Role as BindingRole};
use crate::types::{Argument, CallArguments, DeltaInput, GenericKind, InstantiationCheck, Type};
use crate::{codes, error};

use super::declarations::{Form, Kind, generic_forms};
use super::lengths::Tries;
use super::{Around, Binder, Holds, Id, Position, Reader, type_position};

/// GEN-8, ERR-9: the entries paired with CallArguments, excluding
/// misplaced tokens. The call reader uses the same order after projection.
pub(crate) fn call_entries(
    body: &OwnerBody,
    entries: impl Iterator<Item = Use>,
) -> impl Iterator<Item = Use> {
    entries.filter(|&entry| walk::form(body, entry) != WrittenForm::Error)
}

/// GEN-8: the written entries of `used`'s generic list in the order of its
/// CallArguments, for a reader that checks each argument where it is written.
pub(crate) fn generic_entries(body: &OwnerBody, used: Use) -> Vec<Use> {
    generic_list(body, used).map_or_else(Vec::new, |list| {
        call_entries(body, list.entries.into_iter()).collect()
    })
}

/// GEN-8: report a rejected entry where it was written. An implicit
/// argument has only the location of the application.
pub(crate) fn generic_location(
    body: &OwnerBody,
    used: Use,
    index: usize,
    application: Location,
) -> Location {
    entry_location(body, &generic_entries(body, used), index, application)
}

/// [`generic_location`] of the entry at `index` of `entries`, which
/// [`generic_entries`] gave: for a reader that asks for several of them.
pub(crate) fn entry_location(
    body: &OwnerBody,
    entries: &[Use],
    index: usize,
    application: Location,
) -> Location {
    entries.get(index).map_or(application, |&entry| {
        let origin = body.origin(walk::own(body, entry).at);
        Location::new(application.file, origin.span)
    })
}

/// TYPE-16/18, #1649: the preorder range a written type's nesting is
/// judged in, in the owner of `used`. Where `used` writes a generic
/// list, the list's written node: a construction's configuration and
/// arguments are no part of the type it writes, and stand after it.
/// Otherwise the whole subtree of the use.
pub(crate) fn written_type_range(body: &OwnerBody, used: Use) -> Range<u32> {
    generic_list(body, used).map_or_else(
        || {
            let origin = body.origin(used.at);
            origin.source_order
                ..origin
                    .source_order
                    .saturating_add(origin.written_node_count)
        },
        |list| list.range,
    )
}

/// The generic arguments written in the list of the application `used`:
/// each `<…>` entry, in written order, the tokens the parser could not
/// place included.
pub(super) struct GenericList {
    /// Where the list is written, `<` to `>`.
    pub(super) span: Span,
    /// The preorder range of its written node, entries included.
    range: Range<u32>,
    /// Its entries.
    pub(super) entries: Vec<Use>,
}

/// The generic argument list written in the node of `used`: a named
/// type's, a construction's, a function reference's or an
/// instantiation's. `None` where it writes none. The list has no term of
/// its own: its entries are the application's generic inputs, and its
/// written node the first argument list inside the node, which stands
/// before any other part of it that holds one.
pub(super) fn generic_list(body: &OwnerBody, used: Use) -> Option<GenericList> {
    let used = walk::own(body, used);
    let used = match body.term(used.term) {
        // An undecided run: its constructor reading.
        Term::Select { arms, .. } => walk::own(body, arms.first()?.body),
        _ => used,
    };
    let Term::Apply { head, inputs } = body.term(used.term) else {
        return None;
    };
    if !matches!(
        head,
        Head::Primitive(Primitive::Specialize | Primitive::Instantiate) | Head::Callable(_)
    ) {
        return None;
    }
    // The list ends before the first input that is no generic argument
    // and has a node of its own: a construction's configuration and
    // arguments. A callee is written before the list.
    let before = inputs
        .iter()
        .filter(|input| {
            input.role != Role::Generic
                && !matches!(input.role, Role::Operand(Operand::Callee | Operand::Target))
        })
        .map(|input| body.origin(input.at))
        .filter(|origin| origin.is_written())
        .map(|origin| origin.span.start)
        .min()
        .unwrap_or(u32::MAX);
    let at = body.origin(used.at);
    // GEN-8: even an empty written list has an arity and a report span.
    let list = walk::written_within(body, used, at.span.start, before)
        .find(|origin| origin.form == WrittenForm::GenericArgs)?;
    Some(GenericList {
        span: list.span,
        range: list.source_order..list.source_order.saturating_add(list.written_node_count),
        entries: inputs
            .iter()
            .filter(|input| input.role == Role::Generic)
            .map(|input| input.value)
            .collect(),
    })
}

impl Reader<'_> {
    // ---- Finding the types ----

    /// Reads every type written under `roots` that has not been read,
    /// in written order.
    ///
    /// The walk keeps a stack of what is left to visit, so a deep body
    /// costs no call stack here.
    pub(super) fn scan(&mut self, roots: impl IntoIterator<Item = Use>) {
        let body = self.body();
        for written in walk::written(body, roots) {
            let node = Use {
                term: written.term,
                at: written.site,
            };
            match body.term(node.term) {
                _ if type_position(body, node) => {
                    // A type inside another is read with it, and the
                    // arguments of a constructor with the constructor.
                    let inside = self.inside_type(node);
                    // A constant that a constraint compares with a
                    // value is one too: no type is written there
                    // (UNIT-13).
                    if !inside
                        && !self.compared_constant(node)
                        && !self.constraint_pack_key(node)
                        // GEN-18: this operand names a formal function,
                        // rather than writing a type.
                        && !self.parent_use(node).is_some_and(|parent| {
                            crate::laws::requirement(self.module, (self.owner, body), parent)
                                .is_some()
                        })
                    {
                        self.outermost(node);
                    }
                }
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                } if matches!(
                    self.holds(node),
                    Holds::Relation | Holds::Set | Holds::PredicateCall
                ) && self.indexed_pack(node) =>
                {
                    self.outermost(node);
                }
                // EXPR-34: "`T is S` asks the same of a type".
                Term::Ref(NameKey::Lexical(_))
                    if self.tested_type(node) || self.field_domain_type(node) =>
                {
                    if !self.read.contains_key(&node.term) {
                        let ty = self.named(node, Position::PLAIN);
                        self.record(node, self.span(node), ty);
                    }
                }
                Term::Apply {
                    head: Head::Primitive(Primitive::Specialize),
                    ..
                } => self.constructor(node),
                Term::Apply {
                    head: Head::Callable(callee),
                    ..
                } if walk::written_callee(body, node).is_some() => match body.term(callee.term) {
                    Term::Ref(NameKey::Lexical(_)) => self.constructor(node),
                    Term::Ref(NameKey::Builtin(word)) if &**word == "delta" => {
                        self.delta_constructor(node)
                    }
                    _ => {}
                },
                // GEN-14: only resolution can commit the constructor arm.
                Term::Select { arms, .. }
                    if matches!(
                        arms.first().map(|arm| &arm.test),
                        Some(Match::Static(StaticChoice::Constructor { .. }))
                    ) =>
                {
                    if self.module.decided(self.owner, node) == Some(true) {
                        self.constructor(node);
                    }
                }
                Term::Apply {
                    head: Head::Primitive(Primitive::Instantiate),
                    ..
                } => {
                    // An adaptor's `serves` is read with its signature.
                    if !matches!(
                        body.declaration.role,
                        OwnerRole::Adaptor | OwnerRole::NativeAdaptor
                    ) {
                        self.instantiation(node);
                    }
                }
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(_)),
                    ..
                } if super::has_category(body, node.term) => {
                    if let Some(left) = super::first_operand(body, node.term)
                        && !type_position(self.body(), left)
                        && !self.indexed_pack(left)
                    {
                        self.diagnostics.emit(crate::error(
                            hgl_diagnostics::Category::Type,
                            crate::codes::TYPE_NOT_A_TYPE,
                            self.location(left),
                            "a category membership needs a type".to_string(),
                            "GEN-3",
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    /// GEN-10e: the sole name in field_types is written as an expression,
    /// but a struct there needs its arguments just as in a type annotation.
    fn field_domain_type(&self, node: Use) -> bool {
        let body = self.body();
        if !matches!(
            body.parents.root(node.term),
            Some(crate::body::Slot::Requires | crate::body::Slot::OrderCondition)
        ) {
            return false;
        }
        let Around::Input { parent, input } = self.around(node) else {
            return false;
        };
        input.role == Role::Positional
            && matches!(body.term(parent.term), Term::Apply { head: Head::Callable(callee), .. }
            if self.name_of(*callee).is_some_and(|name| name.text.as_ref() == "field_types"))
            && matches!(self.binding(node), Some(Binding::Declarations { module, declarations })
                if declarations.iter().any(|&index|
                    self.program.modules[*module].declarations[index].kind == DeclarationKind::Struct))
    }

    /// EXPR-34: whether `used` is the left side of an `is` and names a type
    /// by itself: a type parameter, or a struct. One with its generic
    /// arguments, and a pack's member, are types wherever they are written.
    fn tested_type(&self, used: Use) -> bool {
        let body = self.body();
        let tested = body
            .parents
            .parent(used.term)
            .is_some_and(|(parent, edge)| {
                edge == walk::Edge::Input(0)
                    && matches!(
                        body.term(parent.term),
                        Term::Apply {
                            head: Head::Primitive(Primitive::Predicate(Predicate::Is)),
                            ..
                        }
                    )
            });
        tested
            && match self.binding(used) {
                // GEN-13: a generic value parameter is a value.
                Some(Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                }) => self.generics.iter().any(|generic| {
                    // GEN-13a, condition 4: one whose kind nothing
                    // determines is what the call supplies.
                    generic.at == *at && !matches!(generic.kind, GenericKind::Value(_))
                }),
                Some(Binding::Declarations {
                    module,
                    declarations,
                }) => declarations.iter().any(|&index| {
                    self.program.modules[*module].declarations[index].kind
                        == DeclarationKind::Struct
                }),
                _ => false,
            }
    }

    /// True when the type `used` stands inside another type, or in a
    /// generic argument list, where it is read with what holds it. A type
    /// the parser recovered stands where its recovery gap does: the gap's
    /// primary edge leads to the input the gap fills.
    fn inside_type(&self, used: Use) -> bool {
        let body = self.body();
        match self.around(used) {
            Around::Edge { parent, .. } if walk::own(body, parent).term == used.term => {
                self.inside_type(parent)
            }
            Around::Input { parent, input } if super::direct_input(body, input) => {
                match body.term(parent.term) {
                    Term::Apply {
                        head: Head::Primitive(Primitive::Type(_)),
                        ..
                    } => type_position(
                        body,
                        Use {
                            term: parent.term,
                            at: body.term_site(parent.term),
                        },
                    ),
                    Term::Apply {
                        head:
                            Head::Primitive(Primitive::Specialize | Primitive::Instantiate)
                            | Head::Callable(_),
                        ..
                    } => input.role == Role::Generic,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// GEN-8, GEN-10, GEN-14: an instance request names a callable (or a
    /// value/temporal pair). Check its target, arity (including bounded
    /// positional packs and rejecting written named packs), argument kinds,
    /// and dependent value types without filling open `_` arguments.
    fn instantiation(&mut self, node: Use) {
        let Some(list) = generic_list(self.body(), node) else {
            return;
        };
        let Some(name) = self.name_of(node) else {
            return;
        };
        let at = self.at(name.span);
        let targets = self.callables_named(node);
        if targets.is_empty() {
            if matches!(self.binding(node), Some(Binding::Declarations { .. })) {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_INVALID_APPLICATION,
                    at,
                    format!("`{}` does not name a callable for this request", name.text),
                    "GEN-8",
                ));
            }
            self.arguments(
                &list,
                Position::OPEN,
                None,
                None,
                false,
                &mut Tries::default(),
            );
            return;
        }

        if targets.len() == 1 {
            let callee = targets[0];
            let arguments = self.check_instantiation_target(&list, at, callee);
            self.instantiation_checks.push(InstantiationCheck {
                owner: self.owner,
                request: node,
                at: self.location(node),
                callee,
                arguments,
            });
            return;
        }

        // FN-4, GEN-8: each role of a pair may declare its own generic
        // parameter list. Probe each role against the written request without
        // duplicating recorded types or diagnostics. The probes report into a
        // sink of their own, which shows each fault: the reader's does not
        // grow by a report that it has already (ERR-9). `mem::take` leaves an
        // empty sink in its place and gives the reader's back, to be restored.
        let reported = std::mem::take(self.diagnostics);
        let snapshot = self.snapshot_instantiation();
        let mut probed = Vec::with_capacity(targets.len());
        for &callee in &targets {
            self.restore_instantiation(&snapshot);
            let arguments = self.check_instantiation_target(&list, at, callee);
            let emitted = std::mem::take(self.diagnostics);
            let emitted = emitted.as_slice();
            let signature_errors = emitted
                .iter()
                .filter(|report| is_instantiation_signature_error(report))
                .count();
            let only_count_error = !emitted.is_empty()
                && emitted
                    .iter()
                    .all(|report| report.code.as_str() == codes::GENERIC_ARGUMENT_COUNT);
            let fixed_limit = self.instantiation_fixed_limit(callee);
            probed.push((
                callee,
                arguments,
                emitted.is_empty(),
                signature_errors,
                only_count_error,
                fixed_limit,
            ));
        }
        // What is committed below is reported to the reader's own sink.
        self.restore_instantiation(&snapshot);
        *self.diagnostics = reported;

        let admitting: Vec<(Id, Vec<Argument>, bool)> = probed
            .iter()
            .filter(|(_, _, _, sig_errors, _, _)| *sig_errors == 0)
            .map(|(callee, arguments, clean, _, _, _)| (*callee, arguments.clone(), *clean))
            .collect();

        if !admitting.is_empty() {
            // Commit once for the first clean (or first admitting) role so
            // written types and any inner-type diagnostics are recorded once.
            let chosen = admitting
                .iter()
                .find(|(_, _, clean)| *clean)
                .map(|(callee, _, _)| *callee)
                .unwrap_or(admitting[0].0);
            self.check_instantiation_target(&list, at, chosen);
            for (callee, arguments, _) in admitting {
                self.instantiation_checks.push(InstantiationCheck {
                    owner: self.owner,
                    request: node,
                    at: self.location(node),
                    callee,
                    arguments,
                });
            }
            return;
        }

        // Neither role of the pair admits the request: commit the most
        // informative failure once. When every role fails solely on excess
        // fixed count, report against the role with the highest limit.
        let all_count = probed.iter().all(|(_, _, _, _, count_only, _)| *count_only);
        let chosen = if all_count {
            probed
                .iter()
                .max_by_key(|(_, _, _, _, _, limit)| limit.unwrap_or(0))
                .map(|(callee, ..)| *callee)
                .unwrap_or(targets[0])
        } else {
            probed
                .iter()
                .min_by_key(|(_, _, _, sig_errors, _, _)| *sig_errors)
                .map(|(callee, ..)| *callee)
                .unwrap_or(targets[0])
        };
        self.check_instantiation_target(&list, at, chosen);
    }

    /// Checks one callable declaration against a written `instantiate`
    /// argument list: arity, pack cardinality (GEN-8, GEN-10), argument
    /// kinds (GEN-14), and dependent value types (GEN-8, GEN-13).
    fn check_instantiation_target(
        &mut self,
        list: &GenericList,
        at: Location,
        callee: Id,
    ) -> Vec<Argument> {
        let (module, index) = callee;
        let declaration = &self.program.modules[module].declarations[index];
        let declared = self.body_of(callee).map(|(_, body)| body);
        let forms = declared.map(generic_forms).unwrap_or_default();
        let named_packs = declared.map(named_pack_names).unwrap_or_default();
        let slots = written_slots(&forms, &named_packs);
        let fixed_count = fixed_slots(&forms, &slots);
        let positional_pack = slots.get(fixed_count).and_then(|&slot| match forms[slot] {
            (_, name, Form::Pack(minimum, maximum)) => {
                Some((name.text.to_string(), minimum, maximum))
            }
            _ => None,
        });
        // ERR-9, GEN-8: stray tokens consume no argument slot.
        let args: Vec<Use> = list
            .entries
            .iter()
            .copied()
            .filter(|argument| self.form(*argument) != WrittenForm::Error)
            .collect();
        let given = args.len();
        match positional_pack {
            None => {
                // GEN-8: a fixed parameter list (or one with only a named
                // pack, whose types are never written) accepts at most
                // `fixed_count` written arguments.
                if given > fixed_count {
                    self.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::GENERIC_ARGUMENT_COUNT,
                            at,
                            format!(
                                "the generic argument count for `{}` is {given}, above its limit of {fixed_count}",
                                declaration.name,
                            ),
                            "GEN-8",
                        )
                        .with_related(declaration.at, "declared here"),
                    );
                }
            }
            Some((pack_name, minimum, maximum)) if given > fixed_count => {
                // GEN-8, GEN-10: written arguments past the fixed slots
                // supply the positional pack. A lone `_` retains the pack
                // open; otherwise enforce the pack's cardinality bounds.
                let pack_args = &args[fixed_count..];
                let pack_given = pack_args.len() as u64;
                let has_hole = pack_args
                    .iter()
                    .any(|argument| self.form(*argument) == WrittenForm::Hole);
                let retains_pack = pack_given == 1 && has_hole;
                if !retains_pack {
                    if let Some(max) = maximum
                        && pack_given > max
                    {
                        let direction = if maximum == Some(minimum) {
                            "exactly"
                        } else {
                            "at most"
                        };
                        let word = if max == 1 { "argument" } else { "arguments" };
                        self.diagnostics.emit(
                            error(
                                Category::Type,
                                codes::PACK_CARDINALITY,
                                at,
                                format!(
                                    "the pack `{pack_name}` takes {direction} {max} {word} and is given {pack_given}"
                                ),
                                "GEN-10",
                            )
                            .with_related(declaration.at, "declared here"),
                        );
                    } else if !has_hole && pack_given < minimum {
                        let direction = if maximum == Some(minimum) {
                            "exactly"
                        } else {
                            "at least"
                        };
                        let word = if minimum == 1 {
                            "argument"
                        } else {
                            "arguments"
                        };
                        self.diagnostics.emit(
                            error(
                                Category::Type,
                                codes::PACK_CARDINALITY,
                                at,
                                format!(
                                    "the pack `{pack_name}` takes {direction} {minimum} {word} and is given {pack_given}"
                                ),
                                "GEN-10",
                            )
                            .with_related(declaration.at, "declared here"),
                        );
                    }
                }
            }
            Some(_) => {}
        }
        self.arguments(
            list,
            Position::OPEN,
            Some(callee),
            None,
            false,
            &mut Tries::default(),
        )
    }

    /// Fixed written argument limit for `callee`, when it has no positional
    /// pack. Used to select the clearest count diagnostic across a pair.
    fn instantiation_fixed_limit(&self, callee: Id) -> Option<usize> {
        let declared = self.body_of(callee).map(|(_, body)| body);
        let forms = declared.map(generic_forms).unwrap_or_default();
        let named_packs = declared.map(named_pack_names).unwrap_or_default();
        let slots = written_slots(&forms, &named_packs);
        let fixed = fixed_slots(&forms, &slots);
        (fixed == slots.len()).then_some(fixed)
    }

    fn snapshot_instantiation(&self) -> InstantiationSnapshot {
        InstantiationSnapshot {
            written_len: self.written.len(),
            delta_inputs: self.delta_inputs.len(),
            key_type_inputs: self.key_type_inputs.len(),
            set_blocks: self.set_blocks.len(),
            ordinary_inputs: self.ordinary_inputs.len(),
            struct_applications: self.struct_applications.len(),
            calls_len: self.calls.len(),
            read: self.read.clone(),
        }
    }

    fn restore_instantiation(&mut self, snapshot: &InstantiationSnapshot) {
        self.written.truncate(snapshot.written_len);
        self.delta_inputs.truncate(snapshot.delta_inputs);
        self.key_type_inputs.truncate(snapshot.key_type_inputs);
        self.set_blocks.truncate(snapshot.set_blocks);
        self.ordinary_inputs.truncate(snapshot.ordinary_inputs);
        self.struct_applications
            .truncate(snapshot.struct_applications);
        self.calls.truncate(snapshot.calls_len);
        self.read = snapshot.read.clone();
    }

    /// Every callable declaration (function, native function, or operator)
    /// that `node`'s name binds to, in declaration order (FN-4).
    fn callables_named(&self, node: Use) -> Vec<Id> {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(node)
        else {
            return Vec::new();
        };
        declarations
            .iter()
            .copied()
            .filter(|&index| {
                self.program.modules[*module].declarations[index]
                    .kind
                    .instantiates()
            })
            .map(|index| (*module, index))
            .collect()
    }

    /// The relation `node` is an operand of, its use, where it is one:
    /// directly, or as a member of the set on one side of it.
    fn relation_of(&self, node: Use) -> Option<(Use, Option<Use>)> {
        let parent = self.parent_use(node)?;
        match self.holds(node) {
            Holds::Relation => Some((parent, None)),
            Holds::Set => {
                let relation = self.parent_use(parent)?;
                (self.holds(parent) == Holds::Relation).then_some((relation, Some(parent)))
            }
            _ => None,
        }
    }

    /// The operands of the relation `relation`, as written: each input
    /// the parser's tree holds a node for.
    fn relation_operands(&self, relation: Use) -> Vec<Use> {
        let body = self.body();
        match body.term(relation.term) {
            Term::Apply { inputs, .. } => inputs
                .iter()
                .map(|input| input.value)
                .filter(|value| !super::missing(body, *value))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The members of the set `set`, as written.
    fn set_members(&self, set: Use) -> Vec<Use> {
        self.relation_operands(set)
    }

    /// GEN-3: the builder has already distinguished membership,
    /// equality, inequality and identity.
    fn predicate(&self, relation: Use) -> Option<Predicate> {
        let body = self.body();
        match body.term(walk::own(body, relation).term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(predicate)),
                ..
            } => Some(*predicate),
            _ => None,
        }
    }

    /// TIME-8 admits a capability type listed directly in the type set
    /// of an operator declaration's membership (GEN-3).
    pub(super) fn operator_type_member(&self, node: Use) -> bool {
        if self.holds(node) != Holds::Set {
            return false;
        }
        let Some(set) = self.parent_use(node) else {
            return false;
        };
        if self.holds(set) != Holds::Relation {
            return false;
        }
        let Some(relation) = self.parent_use(set) else {
            return false;
        };
        let operands = self.relation_operands(relation);
        let (Some(left), Some(right)) = (operands.first(), operands.get(1)) else {
            return false;
        };
        right.term == set.term
            && self.predicate(relation) == Some(Predicate::Membership)
            && matches!(
                self.body().parents.root(relation.term),
                Some(crate::body::Slot::Requires | crate::body::Slot::OrderCondition)
            )
            && self.body().declaration.role == crate::body::OwnerRole::Operator
            && self.constraint_type(*left)
            && self
                .set_members(set)
                .into_iter()
                .all(|member| self.constraint_type(member))
    }

    /// Constraint operands share a parser form for type and value names.
    fn constraint_type(&self, operand: Use) -> bool {
        (type_position(self.body(), operand) || self.indexed_pack(operand))
            && !self.names_a_generic_value(operand)
            && !self.names_a_constant(operand)
            && !self.names_a_parameter(operand)
            && !self.constraint_pack_key(operand)
    }

    /// True when `operand` names a parameter of the function, which a
    /// `requires` does not read, one marked `const` included: GEN-3 is of
    /// "a declaration's generic parameters", and a `const` parameter is
    /// "fixed when the graph is built" (FN-1). It is read as the type it
    /// is not, and is reported.
    fn names_a_parameter(&self, operand: Use) -> bool {
        self.named_type(operand)
            && self.bare_named_type(operand)
            && matches!(
                self.binding(operand),
                Some(Binding::Local {
                    kind: LocalKind::Parameter,
                    ..
                })
            )
    }

    /// True when `node`, which the parser read as a type, names a
    /// constant of a module (UNIT-13).
    fn names_a_constant(&self, node: Use) -> bool {
        if !self.named_type(node)
            || !matches!(
                self.body().term(walk::own(self.body(), node).term),
                Term::Ref(_)
            )
        {
            return false;
        }
        matches!(
            self.binding(node),
            Some(Binding::Declarations { module, declarations })
                if declarations.iter().any(|&declaration| {
                    self.program.modules[*module].declarations[declaration].kind
                        == DeclarationKind::Constant
                })
        )
    }

    /// True when `node`, which the parser read as a type, names a
    /// constant of a module that a constraint compares with a value: an
    /// operand of `==`, or of `in` or a member of its set, whose other
    /// side is a generic value parameter, a parameter, a pack key a
    /// quantifier binds (GEN-17a), a literal or another constant. UNIT-13:
    /// "A constant is read by its name wherever an ordinary value is."
    /// GEN-3: a `requires` may use "equalities, the membership of a
    /// constant in a set of constants". `N == C` and `N in {C, 5}` so
    /// compare `N` with the constant's value, which is read where the
    /// condition is told (`crate::constant`). Beside a type, `T == C`, it
    /// is left to be read as the type it is not, and is reported.
    fn compared_constant(&self, node: Use) -> bool {
        if !self.names_a_constant(node) {
            return false;
        }
        // UNIT-13, GEN-16h: a braced option may take a constant.
        // Its declaration decides whether a type is required instead.
        if matches!(self.around(node), Around::Input { parent, input }
            if matches!(input.role, Role::Configuration(_))
                && self.predicate(parent) == Some(Predicate::Call))
        {
            return true;
        }
        // The relation, and the operand on the other side of it.
        let Some((relation, set)) = self.relation_of(node) else {
            return false;
        };
        let inside = set.unwrap_or(node);
        let others: Vec<Use> = self
            .relation_operands(relation)
            .into_iter()
            .filter(|operand| operand.term != inside.term)
            .collect();
        let compares = matches!(
            self.predicate(relation),
            Some(Predicate::Equal | Predicate::NotEqual | Predicate::Membership)
        );
        compares
            && !others.is_empty()
            && others.iter().all(|other| {
                !type_position(self.body(), *other)
                    || self.names_a_generic_value(*other)
                    || self.names_a_parameter(*other)
                    || self.constraint_pack_key(*other)
                    || self.names_a_constant(*other)
            })
    }

    /// A generic value parameter of the declaration, by its settled kind.
    fn names_a_generic_value(&self, operand: Use) -> bool {
        self.named_type(operand)
            && matches!(self.binding(operand),
                Some(Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                }) if self.generics.iter().any(|generic| {
                    generic.at == *at && Kind::of(&generic.kind) == Kind::Value
                })
            )
    }

    // ---- Constructors ----

    /// `Box<i64>(value: 7)`: the type a constructor names.
    fn constructor(&mut self, node: Use) {
        let body = self.body();
        let span = match (used_start(body, node), generic_list(body, node)) {
            (Some(start), Some(list)) => Span::new(start, list.span.end),
            _ => return,
        };
        if self.read.contains_key(&node.term) {
            return;
        }
        // GEN-10, ERR-9: a declined expansion has no known argument
        // list. Publish no call arguments for the value reader.
        if !self.check_expansions(node) {
            self.record(node, span, Type::Unknown);
            return;
        }
        // GEN-8: "A call may supply its generic arguments as a generic
        // constructor does, `count<i64>(3)`." The name is then a
        // function or an operator, and no type is written: the
        // arguments are kept for the pass that reads the call, which
        // knows what the callee's parameters are.
        if self.names_callable(node)
            && let Some(list) = generic_list(body, node)
        {
            // GEN-29: an expansion for no type pack of the callee, or of
            // either member of a pair. FN-4: value code selects a pair's
            // value member, so that one alone is held to it there.
            let mut callees = self.callables_named(node);
            if self.value_function && callees.len() > 1 {
                let value: Vec<Id> = callees
                    .iter()
                    .copied()
                    .filter(|&(module, index)| {
                        self.program.modules[module].declarations[index]
                            .kind
                            .binding_role()
                            == Some(BindingRole::Value)
                    })
                    .collect();
                if !value.is_empty() {
                    callees = value;
                }
            }
            if !callees.is_empty() && !self.check_call_expansions(node, &callees) {
                self.record(node, span, Type::Unknown);
                return;
            }
            // Where another member takes the expansions, the member the
            // value reader selects is held to them there.
            let declined = self.declined_expansions(node, &callees);
            // ERR-9, GEN-8: keep places aligned with the arguments read.
            let places: Vec<Location> = call_entries(body, list.entries.iter().copied())
                .map(|argument| self.location(argument))
                .collect();
            let callee = self.callable_named(node);
            let paired = self.callable_has_pair(node);
            // GEN-7o, TST-5: a temporal function's type argument may
            // supply a signal. Its uses are checked in the instance.
            let temporal = callees.iter().any(|&(module, index)| {
                matches!(
                    self.program.modules[module].declarations[index].kind,
                    DeclarationKind::Function(BindingRole::Temporal)
                )
            });
            let arguments = self.arguments(
                &list,
                Position {
                    signal: temporal,
                    ..Position::ARGUMENT
                },
                None,
                callee,
                paired,
                &mut Tries::default(),
            );
            self.read.insert(node.term, Type::Unknown);
            self.calls.push((
                crate::body::TermKey::new(self.owner, node.term),
                CallArguments {
                    at: self.at(span),
                    arguments: places.into_iter().zip(arguments).collect(),
                    declined,
                },
            ));
            return;
        }
        let ty = self.named(node, Position::PLAIN);
        self.record(node, span, ty);
    }

    /// The function or operator the name `node` uses is bound to: the
    /// first of a pair (FN-4). A contextual Type argument of a pair is
    /// deferred until the expression reader selects a role.
    pub(super) fn callable_named(&self, node: Use) -> Option<Id> {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(node)
        else {
            return None;
        };
        declarations
            .iter()
            .copied()
            .find(|&index| {
                matches!(
                    self.program.modules[*module].declarations[index].kind,
                    DeclarationKind::Function(_) | DeclarationKind::Mesh | DeclarationKind::Dispatch
                        | DeclarationKind::NativeFunction(_)
                        | DeclarationKind::Operator
                        | DeclarationKind::Interface(_)
                        // `bind store<f64>` (SVC-3b item 4).
                        | DeclarationKind::Adaptor
                        | DeclarationKind::NativeAdaptor
                )
            })
            .map(|index| (*module, index))
    }

    /// FN-4/6: generic kinds belong to the selected definition of a pair.
    fn callable_has_pair(&self, node: Use) -> bool {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(node)
        else {
            return false;
        };
        let has = |role| {
            declarations.iter().any(|&index| {
                self.program.modules[*module].declarations[index]
                    .kind
                    .binding_role()
                    == Some(role)
            })
        };
        has(BindingRole::Value) && has(BindingRole::Temporal)
    }

    /// True when the name `node` uses is bound to a function or an
    /// operator, and to no type.
    fn names_callable(&self, node: Use) -> bool {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(node)
        else {
            return false;
        };
        let kind = |index: &usize| self.program.modules[*module].declarations[*index].kind;
        let is_type = declarations.iter().any(|index| {
            matches!(
                kind(index),
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
            )
        });
        let is_callable = declarations.iter().any(|index| {
            matches!(
                kind(index),
                DeclarationKind::Function(_)
                    | DeclarationKind::Mesh
                    | DeclarationKind::Dispatch
                    | DeclarationKind::NativeFunction(_)
                    | DeclarationKind::Operator
                    | DeclarationKind::Interface(_)
                    | DeclarationKind::Adaptor
                    | DeclarationKind::NativeAdaptor
            )
        });
        is_callable && !is_type
    }

    /// `delta<list<f64>>(added: values)`: the shape a delta is of.
    fn delta_constructor(&mut self, node: Use) {
        let Some(list) = generic_list(self.body(), node) else {
            return;
        };
        let span = Span::new(self.span(node).start, list.span.end);
        if self.read.contains_key(&node.term) {
            return;
        }
        let shape = self.list_inner(&list, Position::PLAIN);
        // TYPE-16/18: retain the same operand evidence as a written
        // delta type before normalizing the constructor's result type.
        self.delta_inputs.push(DeltaInput {
            key: crate::body::TermKey::new(self.owner, node.term),
            at: self.at(span),
            payload: shape.clone(),
        });
        self.record(node, span, Type::delta(shape));
    }

    /// The one type in a generic argument list, read for `position`.
    fn list_inner(&mut self, list: &GenericList, position: Position) -> Type {
        list.entries
            .iter()
            .copied()
            .find(|entry| type_position(self.body(), *entry))
            .map_or(Type::Unknown, |inner| self.type_(inner, position))
    }
}

/// Snapshot of reader buffers used while probing the two roles of a paired
/// callable for an `instantiate` request (FN-4, GEN-8).
struct InstantiationSnapshot {
    written_len: usize,
    delta_inputs: usize,
    key_type_inputs: usize,
    set_blocks: usize,
    ordinary_inputs: usize,
    struct_applications: usize,
    calls_len: usize,
    read: std::collections::HashMap<TermId, Type>,
}

/// True for diagnostics that reject an `instantiate` request's generic
/// signature (arity, pack cardinality, argument kind, or value type) rather
/// than an unrelated error inside a written type argument.
fn is_instantiation_signature_error(diagnostic: &hgl_diagnostics::Diagnostic) -> bool {
    matches!(
        diagnostic.code.as_str(),
        codes::GENERIC_ARGUMENT_COUNT
            | codes::PACK_CARDINALITY
            | codes::GENERIC_ARGUMENT_KIND
            | codes::TYPE_MISMATCH
            | codes::GENERIC_ARGUMENT_CONSTANT
            | codes::CONSTANT_FAILURE
            | codes::MEMBER_UNKNOWN
            | codes::ENUM_CONTEXT
            | codes::SET_DUPLICATE_MEMBER
            | codes::DICT_DUPLICATE_KEY
            | codes::NAME_UNKNOWN
    )
}

/// Names of generic type packs used as named packs (`...{Fields}` or
/// `...{endpoint<Fields>}`) in a declaration's parameter list (FN-8,
/// GEN-8): its own parameters, its configuration's left out.
pub(super) fn named_pack_names(body: &OwnerBody) -> Vec<String> {
    let mut names = Vec::new();
    for parameter in &body.declaration.parameters {
        let Some(pack) = parameter.annotation.filter(|annotation| {
            super::constructor_of(body, *annotation) == Some(TypeConstructor::Pack)
        }) else {
            continue;
        };
        // The pack's first part, and an endpoint's payload under it.
        let first = |used: Use| -> Option<Use> {
            match body.term(walk::own(body, used).term) {
                Term::Apply { inputs, .. } => inputs
                    .first()
                    .map(|input| input.value)
                    .filter(|value| !super::missing(body, *value)),
                _ => None,
            }
        };
        let inner = first(pack);
        let payload = inner
            .filter(|ty| super::constructor_of(body, *ty) == Some(TypeConstructor::Endpoint))
            .and_then(first);
        let bare = |ty: &Use| {
            type_position(body, *ty)
                && matches!(
                    body.term(walk::own(body, *ty).term),
                    Term::Ref(NameKey::Lexical(path)) if !path.iter().any(TokenSite::is_qualifier)
                )
        };
        if let Some(name) = payload
            .or(inner)
            .filter(bare)
            .and_then(|ty| walk::tokens(body, ty).find(|token| token.is_identifier()))
        {
            names.push(name.text.to_string());
        }
    }
    names
}

/// The places among `forms` a written generic argument can be given to,
/// in order: each but a named pack's, whose types are never written
/// (GEN-8b). [`crate::types::Signature::written_generics`] says it of a
/// signature, once there is one.
pub(super) fn written_slots(
    forms: &[(&Binder, &TokenSite, Form)],
    named_packs: &[String],
) -> Vec<usize> {
    forms
        .iter()
        .enumerate()
        .filter(|(_, (_, name, form))| {
            !(matches!(form, Form::Pack(..))
                && named_packs.iter().any(|named| *named == *name.text))
        })
        .map(|(slot, _)| slot)
        .collect()
}

/// How many of the written places `slots` come before a pack's.
fn fixed_slots(forms: &[(&Binder, &TokenSite, Form)], slots: &[usize]) -> usize {
    slots
        .iter()
        .take_while(|&&slot| !matches!(forms[slot].2, Form::Pack(..)))
        .count()
}

/// Where the name of a constructor starts: its alias, when it has one.
fn used_start(body: &OwnerBody, node: Use) -> Option<u32> {
    let callee = walk::written_callee(body, walk::own(body, node))?;
    // UNIT-8, GEN-8: a qualified name is a node of its own, the callee made at it.
    let at = body.origin(callee.at);
    if at.form == WrittenForm::QualifiedName {
        return Some(at.span.start);
    }
    match body.term(callee.term) {
        Term::Ref(NameKey::Lexical(path)) => walk::path_name(path).map(|name| name.span.start),
        _ => None,
    }
}
