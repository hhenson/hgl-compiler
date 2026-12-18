//! Reads type expansions and dependent call packs in the analyser (GEN-10, FN-8, GEN-17).

use hgl_diagnostics::{Category, Location};
use hgl_source::Span;

use super::declarations::{Form, cardinality, generic_forms};
use super::{Around, Holds, Id, Position, Reader, type_input};
use crate::body::terms::{
    CoreName, Head, Input, NameKey, Operand, Primitive, Role, Term, TypeConstructor,
};
use crate::body::walk;
use crate::body::{TokenSite, Use, WrittenForm};
use crate::constant::{self, Fault};
use crate::program::{Binding, DependentPack, LocalKind};
use crate::types::{Constant, GenericKind, Parameter, ReflectedPack, Scalar, Type};
use crate::{codes, error};

impl<'a> Reader<'a> {
    /// GEN-10d, GEN-28 and GEN-30: checks the expansions and the type
    /// pack names among the type arguments `holder` writes, before they
    /// are read. A type pack's name stands among them only as an
    /// expansion's (`pack.unexpanded`), and an expansion's pattern names a
    /// type pack of the declaration (`pack.undeclared`). False where one
    /// of them is rejected, or cannot be read.
    pub(super) fn check_expansions(&mut self, holder: Use) -> bool {
        let body = self.body();
        let Term::Apply { head, inputs } = body.term(arm_of(body, holder).term) else {
            return true;
        };
        // GEN-10d, condition 2: type arguments are a tuple's types and
        // the generic arguments of a struct and of a call. One type
        // written elsewhere, `list<Ts>`, is read as no type (GEN-2).
        let type_arguments = matches!(
            head,
            Head::Primitive(Primitive::Type(TypeConstructor::Tuple) | Primitive::Specialize)
                | Head::Callable(_)
        );
        let mut accepted = true;
        for input in inputs.iter().filter(|input| input.role == Role::Generic) {
            let ty = input.value;
            // GEN-10: only an expansion has a generic input site
            // distinct from the type it wraps.
            if input.at == ty.at {
                // GEN-28 (proposed): the name of a type pack outside an
                // expansion, at the name. The pack an enclosing
                // expansion's pattern names is one type there (GEN-30).
                if type_arguments && let Some(name) = self.unexpanded_pack(ty) {
                    accepted = false;
                    if !self.reported_within(name.span) {
                        self.diagnostics.emit(error(
                            Category::Type,
                            codes::PACK_UNEXPANDED,
                            self.at(name.span),
                            format!(
                                "`{}` is a type pack: write `...{}` to give its types",
                                name.text, name.text
                            ),
                            "GEN-28",
                        ));
                    }
                }
                continue;
            }
            if self.pattern_pack(ty).is_some() {
                continue;
            }
            accepted = false;
            let origin = body.origin(input.at);
            // ERR-9: a missing operand or a name the resolver already
            // rejected has no pattern to diagnose.
            if !body.origin(ty.at).is_written() || self.reported_within(origin.span) {
                continue;
            }
            // GEN-30, condition 4 (proposed): at the expansion's `...`.
            let ellipsis = Span::new(origin.span.start, origin.span.start + 3);
            self.diagnostics.emit(error(
                Category::Type,
                codes::PACK_UNDECLARED,
                self.at(ellipsis),
                "the expansion's pattern names no type pack of its declaration".to_string(),
                "GEN-30",
            ));
        }
        if !accepted && self.in_signature {
            // GEN-13: an unread argument cannot settle a parameter's kind.
            let names: Vec<_> = self.named_generics(holder).collect();
            for at in names {
                self.note_open(at);
            }
        }
        accepted
    }

    /// True where an error is already reported in the file within `span`.
    fn reported_within(&self, span: Span) -> bool {
        self.diagnostics.as_slice().iter().any(|report| {
            report.severity == hgl_diagnostics::Severity::Error
                && report.primary.file == self.file
                && (span.start..span.end.max(span.start + 1)).contains(&report.primary.span.start)
        })
    }

    /// The name `used` writes where it is a lone name of a type pack of
    /// this declaration that no enclosing expansion's pattern takes.
    fn unexpanded_pack(&self, used: Use) -> Option<&'a TokenSite> {
        // A call's generic argument may be read as a value (GEN-14); a
        // name bound to a type pack is the pack either way.
        if !self.bare_named_type(used) {
            return None;
        }
        let pack = self.pack_binding(used)?;
        if self.expanding.contains(&pack) {
            return None;
        }
        self.name_of(used)
    }

    /// GEN-30: the type pack the expansion of `pattern` is of: the first
    /// type pack of the declaration it names, in written order, where a
    /// type stands, and not inside an expansion of its own. `None` where
    /// it names none.
    pub(super) fn pattern_pack(&self, pattern: Use) -> Option<Location> {
        let body = self.body();
        let mut waiting = vec![pattern];
        let mut found: Option<(u32, Location)> = None;
        while let Some(used) = waiting.pop() {
            let used = walk::own(body, used);
            if self.named_type(used)
                && self.bare_named_type(used)
                && let Some(pack) = self.pack_binding(used)
            {
                let start = body.origin(used.at).span.start;
                if found.is_none_or(|(first, _)| start < first) {
                    found = Some((start, pack));
                }
                continue;
            }
            // `Ps[arg]` is one type and `...{T for f}` an element of a
            // pack: neither writes its pack where a type stands.
            if matches!(
                super::constructor_of(body, used),
                Some(TypeConstructor::PackMember | TypeConstructor::Pack)
            ) {
                continue;
            }
            if let Term::Apply { inputs, .. } = body.term(used.term) {
                waiting.extend(
                    inputs
                        .iter()
                        // An expansion inside the pattern takes the pack
                        // it names (GEN-30, condition 2).
                        .filter(|input| {
                            !(input.role == Role::Generic && input.at != input.value.at)
                        })
                        .map(|input| input.value),
                );
            }
        }
        found.map(|(_, pack)| pack)
    }

    /// The pack the expansion that writes `element` is of, where it
    /// writes one: `element` is the type an expansion's `...` wraps.
    pub(super) fn expansion_of(&self, element: Use) -> Option<Location> {
        let Around::Input { input, .. } = self.around(element) else {
            return None;
        };
        if input.role != Role::Generic || input.at == input.value.at {
            return None;
        }
        self.pattern_pack(input.value)
    }

    /// Reads a type argument, `element`, for `position`. An expansion's
    /// pattern that is more than its pack's name is read with the pack
    /// one type in it, and is held as [`Type::Expansion`] (GEN-30).
    pub(super) fn type_argument(&mut self, element: Use, position: Position) -> Type {
        let expansion = self.expansion_of(element);
        let bare = self.named_type(element) && self.bare_named_type(element);
        let Some(pack) = expansion.filter(|_| !bare) else {
            let ty = self.type_(element, position);
            // GEN-30, condition 2: `...Ts` inside a pattern of `Ts` is
            // every type of the pack, where the lone `Ts` is one; it is
            // held as an expansion to tell the two apart.
            return match expansion {
                Some(pack) if self.expanding.contains(&pack) && ty != Type::Unknown => {
                    Type::Expansion {
                        pack,
                        pattern: Box::new(ty),
                    }
                }
                _ => ty,
            };
        };
        self.expanding.push(pack);
        let pattern = self.type_(
            element,
            Position {
                pack: false,
                ..position.part()
            },
        );
        self.expanding.pop();
        if pattern == Type::Unknown {
            return Type::Unknown;
        }
        Type::Expansion {
            pack,
            pattern: Box::new(pattern),
        }
    }

    /// GEN-29 (proposed), condition 1: an expansion among the generic
    /// arguments of a call is written for its callee's type pack alone.
    /// `callees` are the declarations the call may select: one, or the
    /// value and temporal members of a pair (FN-4). An expansion that
    /// stands, for each of them, for a parameter that is no type pack
    /// rejects, at its `...` (`generic.argument_count`). False where one
    /// does.
    pub(super) fn check_call_expansions(&mut self, node: Use, callees: &[Id]) -> bool {
        let mut faults = None;
        for &callee in callees {
            match self.call_expansion_faults(node, callee) {
                Some(found) if !found.is_empty() => {
                    faults.get_or_insert(found);
                }
                _ => return true,
            }
        }
        let Some(faults) = faults else {
            return true;
        };
        for (span, problem) in faults {
            // One already reported still rejects, and is not reported
            // again.
            let Some(problem) = problem else {
                continue;
            };
            self.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                self.at(span),
                problem,
                "GEN-29",
            ));
        }
        false
    }

    /// FN-4, GEN-29: the expansions each member of a pair, `callees`, does
    /// not take, kept for the member the call selects. Empty where only
    /// one callee is left.
    pub(super) fn declined_expansions(
        &self,
        node: Use,
        callees: &[Id],
    ) -> Vec<crate::DeclinedExpansion> {
        if callees.len() < 2 {
            return Vec::new();
        }
        callees
            .iter()
            .flat_map(|&callee| {
                self.call_expansion_faults(node, callee)
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |(span, problem)| (callee, span, problem))
            })
            .map(|(callee, span, problem)| crate::DeclinedExpansion {
                callee,
                at: self.at(span),
                problem,
            })
            .collect()
    }

    /// The expansions among the generic arguments of a call of `callee`
    /// that stand for a parameter of it that is no type pack: the `...`
    /// of each, and what is wrong unless it is already reported. Empty
    /// where there is none; `None` where `callee` has no declaration to
    /// read.
    fn call_expansion_faults(&self, node: Use, callee: Id) -> Option<Vec<(Span, Option<String>)>> {
        let body = self.body();
        let Term::Apply { inputs, .. } = body.term(arm_of(body, node).term) else {
            return None;
        };
        let (name, forms) = self.body_of(callee).map(|(_, declared)| {
            let named = super::scan::named_pack_names(declared);
            let forms: Vec<bool> = generic_forms(declared)
                .iter()
                .filter(|(_, name, form)| {
                    !(matches!(form, Form::Pack(..))
                        && named.iter().any(|named| *named == *name.text))
                })
                .map(|(_, _, form)| matches!(form, Form::Pack(..)))
                .collect();
            (
                self.program.modules[callee.0].declarations[callee.1]
                    .name
                    .clone(),
                forms,
            )
        })?;
        // The written position of the callee's first type pack.
        let first_pack = forms.iter().position(|pack| *pack);
        let mut faults = Vec::new();
        for (index, input) in inputs
            .iter()
            .filter(|input| input.role == Role::Generic)
            .enumerate()
        {
            if input.at == input.value.at || first_pack.is_some_and(|first| index >= first) {
                continue;
            }
            let origin = body.origin(input.at);
            let ellipsis = Span::new(origin.span.start, origin.span.start + 3);
            let problem = match first_pack {
                None => format!("`{name}` declares no type pack for this expansion to give"),
                Some(_) => {
                    format!(
                        "this expansion stands for a parameter of `{name}` that is no type pack"
                    )
                }
            };
            let reported = self.reported_within(origin.span);
            faults.push((ellipsis, (!reported).then_some(problem)));
        }
        Some(faults)
    }

    /// GEN-17: the named pack in a function type names a generic type
    /// pack. `input` is the function type's input that writes it, and
    /// `pack` its pack type.
    pub(super) fn reflected_pack(&mut self, input: &Input, pack: Use) -> Option<ReflectedPack> {
        let body = self.body();
        let written = type_input(body, pack)?;
        if self.bare_named_type(written)
            && let Some(name) = self.name_of(written)
            && let Some(at) = self.pack_binding(written)
        {
            return Some(ReflectedPack {
                at,
                name: name.text.to_string(),
                bounds: cardinality(body, input_cardinality(input)),
            });
        }
        self.diagnostics.emit(error(
            Category::Type,
            codes::PACK_UNDECLARED,
            self.location(written),
            "the function type's named pack must name a generic type pack".to_string(),
            "GEN-17",
        ));
        None
    }

    /// FN-8: `for` names a function parameter and `without` names one or
    /// more generic value parameters supplying a name or set of names.
    /// `pack` is the pack type whose clause it is.
    pub(super) fn dependent_pack(
        &mut self,
        pack: Use,
        parameters: &[Parameter],
    ) -> Option<DependentPack> {
        let body = self.body();
        let Term::Apply { inputs, .. } = body.term(walk::own(body, pack).term) else {
            return None;
        };
        // The clause's names: the callable after `for`, and each key
        // after `without`.
        let name_of = |input: &Input| match body.term(input.value.term) {
            Term::Ref(NameKey::Lexical(path)) => Some((input.value, walk::path_name(path)?)),
            _ => None,
        };
        let (callee, function) = inputs
            .iter()
            .find(|input| input.role == Role::Operand(Operand::For))
            .and_then(name_of)?;
        let exclusions: Vec<_> = inputs
            .iter()
            .filter(|input| input.role == Role::Operand(Operand::Excluded))
            .filter_map(name_of)
            .collect();
        let binding = self.binding(callee)?;
        let function_at = match binding {
            Binding::Local {
                at,
                kind: LocalKind::Parameter,
            } if parameters.iter().any(|parameter| {
                parameter.at == *at && matches!(parameter.ty, Type::Function(_))
            }) =>
            {
                *at
            }
            _ => {
                self.pack_type_error(
                    function,
                    "must name a parameter that takes a function",
                    "FN-8",
                );
                return None;
            }
        };
        let mut without = Vec::new();
        for (reference, name) in exclusions {
            let binding = self.binding(reference)?;
            if let Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } = binding && self.value_type(*at).is_some_and(|ty| {
                *ty == Type::Scalar(Scalar::Str)
                    || matches!(ty, Type::Set(element) if **element == Type::Scalar(Scalar::Str))
            }) {
                without.push(*at);
            } else {
                self.pack_type_error(
                    name,
                    "must name a generic value parameter of type `str` or `set<str>`",
                    "FN-8",
                );
                return None;
            }
        }
        Some(DependentPack {
            function: function_at,
            without,
        })
    }

    /// The two bare names of a pack member in either written form
    /// (GEN-17): `Ps[arg]` read as a type, or as an index whose base and
    /// key are lone names.
    fn pack_member_names(&self, used: Use) -> Option<(Use, Use)> {
        let body = self.body();
        let used = walk::own(body, used);
        let Term::Apply { inputs, .. } = body.term(used.term) else {
            return None;
        };
        let operand = |slot: Operand| {
            inputs
                .iter()
                .find(|input| input.role == Role::Operand(slot))
                .map(|input| input.value)
        };
        let (base, key) = (operand(Operand::Base)?, operand(Operand::Key)?);
        if super::constructor_of(body, used) == Some(TypeConstructor::PackMember) {
            let name = |part: Use| match body.term(part.term) {
                Term::Ref(NameKey::Lexical(path)) => path.first().map(|_| part),
                _ => None,
            };
            return Some((name(base)?, name(key)?));
        }
        // GEN-17: a lone name has no child of its own, a qualified name included.
        let bare_name = |operand: Use| {
            let bare = body.origin(operand.at).form == WrittenForm::Name
                && match body.term(operand.term) {
                    Term::Ref(NameKey::Lexical(path)) => !path.iter().any(TokenSite::is_qualifier),
                    _ => false,
                };
            if bare { Some(operand) } else { None }
        };
        Some((bare_name(base)?, bare_name(key)?))
    }

    /// The parser keeps the ordinary index tree for an ambiguous
    /// operand. It denotes a type here when its base names a type pack.
    pub(super) fn indexed_pack(&self, used: Use) -> bool {
        let body = self.body();
        let direct = walk::own(body, used);
        body.term_site(direct.term) == direct.at
            && matches!(
                body.term(direct.term),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
            && self
                .pack_member_names(used)
                .is_some_and(|(pack, _)| self.pack_binding(pack).is_some())
    }

    /// GEN-17: a key by itself in a constraint is a value, as in
    /// `key in arg_keys(As)`. The parser reads such a bare name as a type.
    pub(super) fn constraint_pack_key(&self, used: Use) -> bool {
        self.named_type(used)
            && self.bare_named_type(used)
            && matches!(self.holds(used), Holds::Relation | Holds::Set)
            && matches!(
                self.binding(used),
                Some(Binding::Local {
                    kind: LocalKind::PackKey,
                    ..
                })
            )
    }

    /// GEN-17: before specialization a member type carries its pack
    /// binding and key. The key's value can be a name or a position.
    pub(super) fn pack_member(&mut self, used: Use) -> Type {
        let Some((base, index)) = self.pack_member_names(used) else {
            return Type::Unknown;
        };
        let (Some(name), Some(key)) = (self.name_of(base), self.name_of(index)) else {
            return Type::Unknown;
        };
        let Some(pack) = self.pack_binding(base) else {
            if self.binding(base).is_some() {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_NOT_A_TYPE,
                    self.at(name.span),
                    format!("`{}` does not name a type pack", name.text),
                    "GEN-17",
                ));
            }
            return Type::Unknown;
        };
        let read = self.constant_scope(|scope| constant::named((self.owner, index), scope));
        let value = read.and_then(|read| {
            let wrong_type = read.ty().is_some_and(|ty| {
                !matches!(
                    ty,
                    Type::Scalar(Scalar::Str | Scalar::I64)
                        | Type::Parameter { .. }
                        | Type::PackMember { .. }
                        | Type::Unknown
                )
            });
            let generic_type = matches!(
                self.binding(index),
                Some(Binding::Local { at, kind: LocalKind::GenericParameter })
                    if self.value_type(*at).is_none()
            );
            if wrong_type || generic_type {
                return Err(Fault::NotConstant);
            }
            constant::fit(read, None, self.program)
        });
        match value {
            Ok(value) => Type::PackMember {
                pack,
                name: name.text.to_string(),
                key: Constant {
                    text: key.text.to_string(),
                    value,
                },
            },
            Err(Fault::Reported) => Type::Unknown,
            Err(_) => {
                self.pack_type_error(
                    key,
                    "must name a compile-time `str` or `i64` pack key",
                    "GEN-17",
                );
                Type::Unknown
            }
        }
    }

    /// True when the named type `used` writes no child of its own: no
    /// qualification and no generic arguments.
    pub(super) fn bare_named_type(&self, used: Use) -> bool {
        let body = self.body();
        match body.term(walk::own(body, used).term) {
            Term::Ref(NameKey::Lexical(path)) => !path.iter().any(TokenSite::is_qualifier),
            _ => false,
        }
    }

    pub(super) fn pack_binding(&self, used: Use) -> Option<Location> {
        let Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } = self.binding(used)?
        else {
            return None;
        };
        self.generics
            .iter()
            .any(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. }))
            .then_some(*at)
    }

    fn pack_type_error(&mut self, name: &TokenSite, expects: &str, rule: &'static str) {
        self.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            self.at(name.span),
            format!("`{}` {expects}", name.text),
            rule,
        ));
    }
}

/// GEN-10: the cardinality written after a function type's pack input,
/// `...{Fields}{1:*}`: the input's own written bound.
fn input_cardinality(input: &Input) -> Option<crate::body::OriginId> {
    match input.role {
        Role::Param(_, bound) => bound,
        _ => None,
    }
}

/// The application `used` writes: of an undecided run, its constructor
/// reading, as [`super::scan::generic_list`] reads it (GEN-14).
fn arm_of(body: &crate::body::OwnerBody, used: Use) -> Use {
    let used = walk::own(body, used);
    match body.term(used.term) {
        Term::Select { arms, .. } => arms.first().map_or(used, |arm| walk::own(body, arm.body)),
        _ => used,
    }
}
