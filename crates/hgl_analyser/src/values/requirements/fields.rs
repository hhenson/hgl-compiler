//! The `field_types(S)` view of a struct's field types (GEN-10). Part of
//! the `requires` checks ([`super`]): what the view of a type is, where
//! it is written, and which requirements its `each` makes known in a
//! loop over the struct's fields.

use super::{Categories, CategorySubject, category_facts};
use crate::body::TokenSite;
use crate::body::terms::CollectionMode;
use crate::declared::MemberTypes;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

use crate::FIELD_TYPES;
use crate::hir;
use crate::program::{Binding, DeclarationKind, LocalKind, Program};
use crate::types::{Argument, Detail, GenericKind, GenericParameter, NamedKind, Type};

/// The view name and the type's name in a `field_types(S)` form, the
/// iterable of an `each` or an `any`.
pub(in crate::values) fn field_view(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let (view, subject) = super::view_operands(source)?;
    (view.bare_name() == Some(FIELD_TYPES)).then_some((view, subject))
}

/// Whether a quantifier ranges over field types (GEN-10).
pub(in crate::values) fn over_fields(node: &SourceUse) -> bool {
    node.quantifier().is_some() && node.iteration_domain().and_then(field_view).is_some()
}

/// GEN-10: the view of `ty`. `Some(Some(types))` for a struct: the
/// declared type of each field, a parent's first, in the order a loop
/// over the struct takes them (CTRL-15), each with the struct's generic
/// arguments in place (TYPE-4). `Some(None)` for a type that is no
/// struct, over which neither quantifier holds. `None` where the type
/// is not known.
pub(in crate::values) fn field_types(program: &Program, ty: &Type) -> Option<Option<Vec<Type>>> {
    match ty {
        Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. } => None,
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            widths,
            arguments,
            ..
        } => {
            let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
            else {
                return None;
            };
            // A type pack takes the arguments its neighbours leave
            // (GEN-10): `Packed<i64, bool>` gives `Ts` both.
            Some(Some(program.specialized_members(
                read,
                arguments,
                widths.as_deref(),
            )?))
        }
        _ => Some(None),
    }
}

/// GEN-10: the type `name` declares, as the subject of a view: the `Row` of
/// `field_types(Row)`. A struct, or an enum or a native type, over which
/// neither quantifier holds. The type reader supplies any defaults.
pub(in crate::values) fn named_subject(program: &Program, name: &SourceUse) -> Option<Type> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(name.owner, name.used)?
    else {
        return None;
    };
    declarations.iter().find_map(|&declaration| {
        let declared = &program.modules[*module].declarations[declaration];
        let kind = match declared.kind {
            DeclarationKind::Struct => {
                if let Some(written) = program.written_of(name.owner, name.used)
                    && let Type::Named {
                        kind: NamedKind::Struct,
                        arguments,
                        ..
                    } = &written.ty
                    && !arguments.is_empty()
                {
                    return Some(written.ty.clone());
                }
                match program.modules[*module].details.get(declaration) {
                    // GEN-10: "one whose only parameter is a pack that
                    // admits none may be named bare", with the empty pack.
                    Some(Detail::Struct(read))
                        if matches!(
                            read.generics.as_slice(),
                            [] | [GenericParameter {
                                kind: GenericKind::Pack { minimum: 0, .. },
                                ..
                            }]
                        ) =>
                    {
                        NamedKind::Struct
                    }
                    _ => return None,
                }
            }
            DeclarationKind::Enum => NamedKind::Enum,
            DeclarationKind::NativeType => NamedKind::Native,
            _ => return None,
        };
        Some(Type::Named {
            widths: None,
            name: declared.name.clone(),
            module: *module,
            declaration,
            arguments: Vec::new(),
            kind,
        })
    })
}

/// GEN-10a, GEN-10f: whether `quantifier`, written in the `requires` of a
/// declaration of `parameters`, tests its body at all for a call that gives
/// it `generics` and `packs`: over no element, and over the fields of a
/// type that is no struct, it does not. `None` where an instance decides.
pub(in crate::values) fn tests_its_body(
    program: &Program,
    parameters: &[GenericParameter],
    (generics, packs): (&[Argument], &[hir::TypePackArgument]),
    quantifier: &SourceUse,
) -> Option<bool> {
    let domain = quantifier.iteration_domain()?;
    let position = |name: &SourceUse| match program.binding_of(name.owner, name.used)? {
        Binding::Local { at, .. } => parameters.iter().position(|generic| generic.at == *at),
        _ => None,
    };
    if let Some((_, subject)) = field_view(domain.clone()) {
        let Some(parameter) = position(&subject) else {
            // `field_types(Row)` names a struct where it is written.
            let Binding::Declarations {
                module,
                declarations,
            } = program.binding_of(subject.owner, subject.used)?
            else {
                return None;
            };
            let details = &program.modules[*module].details;
            return declarations.iter().find_map(|&at| match details.get(at)? {
                Detail::Struct(read) => Some(!read.members.is_empty()),
                _ => None,
            });
        };
        let Argument::Type(ty) = generics.get(parameter)? else {
            return None;
        };
        return Some(field_types(program, ty)?.is_some_and(|types| !types.is_empty()));
    }
    let parameter = position(&super::pack_view(domain)?.1)?;
    let pack = packs.iter().find(|pack| pack.parameter == parameter)?;
    // Whether an instance may still give the pack an element.
    let mut possible =
        pack.infer_from_arguments || pack.forwarded_from.is_some() && !pack.holds_its_source();
    for ty in &pack.types {
        let Some(source) = pack.element_source(ty).0 else {
            return Some(true);
        };
        match super::pack_lengths(program, source) {
            Some((minimum, _)) if minimum > 0 => return Some(true),
            Some((_, Some(0))) => {}
            _ => possible = true,
        }
    }
    (!possible).then_some(false)
}

/// Where the loops of a body bind their names. A type parameter declared at
/// one is the field value of a loop over an `S` (GEN-10h), which stands for
/// a type of its own until an instance reads the loop.
pub(in crate::values) fn field_values(program: &Program, owner: (usize, usize)) -> Vec<Location> {
    if !program.generic_field_loops.contains(&owner) {
        return Vec::new();
    }
    let Some(Some(body)) = program.modules[owner.0].bodies.get(owner.1) else {
        return Vec::new();
    };
    body.locals
        .iter()
        .filter(|local| local.kind == LocalKind::Iteration)
        .map(|local| local.at)
        .collect()
}

/// GEN-10h: a condition on a selected field, with its lexical binder.
pub(super) struct FieldCondition {
    /// The type name introduced by the universal quantifier.
    pub(super) name: TokenSite,
    /// A predicate that holds for every field.
    pub(super) term: SourceUse,
}

impl FieldCondition {
    /// Identity of the bound type, independent of spelling.
    pub(super) fn at(&self) -> Location {
        Location::new(self.term.view().at().file, self.name.span)
    }
}

impl Typer<'_> {
    /// GEN-10: `node` as an `each` over `field_types(S)`, `S` bound to the
    /// generic parameter declared at `subject`: where its name is bound,
    /// and its body.
    pub(super) fn field_quantifier(
        &self,
        node: &SourceUse,
        subject: Location,
    ) -> Option<(TokenSite, SourceUse)> {
        if node.quantifier() != Some(CollectionMode::All) {
            return None;
        }
        let (_, name) = node.iteration_domain().and_then(field_view)?;
        // The parameter the name is bound to, however it is spelled:
        // `s::Row` names no generic parameter `Row`.
        let over_subject = matches!(self.binding(&name), Some(Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        }) if *at == subject);
        let bound = node.quantifier_name().filter(|_| over_subject)?;
        Some((bound.clone(), node.iteration_body()?))
    }

    /// GEN-10h: use the same polarity and alternative rules outside
    /// and inside the quantifier. Compare facts by their resolved binders.
    pub(super) fn field_conditions(
        &self,
        condition: &SourceUse,
        subject: Location,
    ) -> Vec<FieldCondition> {
        let same = |a: &FieldCondition, b: &FieldCondition| self.same_field_condition(a, b);
        Self::guarantees(
            condition,
            true,
            &|term| {
                let Some((name, body)) = self.field_quantifier(term, subject) else {
                    return Vec::new();
                };
                Self::guarantees(
                    &body,
                    true,
                    &|term| {
                        vec![FieldCondition {
                            name: name.clone(),
                            term: term.clone(),
                        }]
                    },
                    &same,
                )
            },
            &same,
        )
    }

    /// Whether `ty`, the field value of a loop over an `S`, is in one of
    /// `asked`, by what each `each` over the fields of `S` states of its
    /// name (GEN-10h).
    pub(super) fn field_category(&self, ty: &Type, asked: Categories) -> Option<bool> {
        let Type::Parameter { at: field, .. } = ty else {
            return None;
        };
        let binding = self
            .flow
            .fields()
            .iter()
            .find(|binding| binding.at == *field)?;
        let Type::Parameter { at: subject, .. } = &binding.over else {
            return None;
        };
        let program = self.env.program;
        let condition = self.env.declaration.written_condition(program)?;
        let mut facts = Vec::new();
        for fact in self.field_conditions(&condition, *subject) {
            let subject = CategorySubject::Parameter(fact.at());
            facts.extend(category_facts(
                &fact.term,
                program,
                self.env.file,
                subject,
                true,
            ));
        }
        asked.told_by(&facts)
    }
}
