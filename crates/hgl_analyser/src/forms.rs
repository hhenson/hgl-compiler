//! Checks the forms of declarations that the grammar admits and a rule
//! rejects.
//!
//! The parser reads one permissive form where the chapters describe
//! several: any parameter may have `const`, a pack and a default, and a
//! native contract body may hold any hooks. Which combinations mean
//! something is decided here, from the declaration alone: no name is
//! looked up and no type is known.
//!
//! The lexer likewise admits one literal the domain does not: 2^63,
//! which is an integer only under a minus (LEX-7).
//!
//! It reads the body tree (`crate::body`, slice 3 of #1254): each
//! owner's descriptor binders, its core terms and the origins they were
//! written at. A rule about how something was written reads the origin's
//! form and tokens (body-tree design, rule 3).

use std::collections::HashSet;
use std::hash::Hash;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_lexer::literal::{MAX_INTEGER_MAGNITUDE, decode_integer};
use hgl_source::{FileId, Span};

use crate::body::terms::{
    Head, Hook, Literal, Operand, Passing, Policy, Primitive, Role, TypeConstructor,
};
use crate::body::walk::{extras, own, reached, roots, written};
use crate::body::{
    BodyStore, ForbiddenWord, OwnerBody, OwnerRole, Slot, Term, TokenSite, Use, WrittenForm,
};
use crate::program::{DeclarationKind, Injectable, Module, Role as CallableRole};
use crate::{codes, error};

/// Checks every declaration of the given module.
pub(crate) fn check(module: &Module, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for declaration in &module.declarations {
        let file = module.files[declaration.file].file;
        // Each declaration a module lists has an owner (#1438).
        let Some(owner) = declaration.owner else {
            continue;
        };
        let body = store.owner(owner);
        if matches!(
            body.declaration.role,
            OwnerRole::Function | OwnerRole::Operator | OwnerRole::NativeFunction
        ) {
            packs(body, file, diagnostics);
        }
        configuration_parameters(body, file, diagnostics);
        if let DeclarationKind::NativeImplementation(role)
        | DeclarationKind::NativeCandidateImplementation(role) = declaration.kind
        {
            hooks(body, file, role, &declaration.name, diagnostics);
        }
        integer_range(body, roots(body), file, diagnostics);
        cardinalities(body, file, diagnostics);
    }
    for test in &module.tests {
        let file = module.files[test.file].file;
        let body = store.owner(test.owner);
        // The test's statements: its block's.
        integer_range(body, body.root(Slot::Body), file, diagnostics);
    }
    for (file, owner) in &module.instantiations {
        let body = store.owner(*owner);
        let file = module.files[*file].file;
        integer_range(body, roots(body), file, diagnostics);
    }
    // RUN-1: an application's run statement is read as a test's
    // block is, and its literals are held to the same.
    if let Some(run) = &module.run {
        let body = store.owner(run.owner);
        let file = module.files[run.file].file;
        integer_range(body, roots(body), file, diagnostics);
    }
    // UNIT-14: and so are the statements that set its store.
    let statements = module.store.iter().map(|store| (store.owner, store.file));
    // SVC-11: and what a `bind` gives.
    let binds = module.binds.iter().map(|bind| (bind.owner, bind.file));
    for (owner, file) in statements.chain(binds) {
        let body = store.owner(owner);
        let file = module.files[file].file;
        integer_range(body, roots(body), file, diagnostics);
    }
}

/// The kind and keyword of each hook of a native implementation's contract body,
/// `start`, `when` or `stop`, in written order (NATIVE-3). None for a
/// declaration with no contract body.
pub(crate) fn native_hooks(body: &OwnerBody) -> Vec<(Hook, &TokenSite)> {
    let Some(contract) = body.root(Slot::Contract) else {
        return Vec::new();
    };
    let Term::Region { steps, tail } = body.term(contract.term) else {
        return Vec::new();
    };
    steps
        .iter()
        .chain(tail)
        .map(|step| own(body, *step))
        // A hook registered in a contract is its marker (`when;`).
        .filter_map(|step| {
            let Term::Apply {
                head: Head::Primitive(Primitive::Hook(kind)),
                ..
            } = body.term(step.term)
            else {
                return None;
            };
            let (_, word) = body.origin(step.at).tokens.first()?;
            Some((*kind, word))
        })
        .collect()
}

/// FN-18 permits ordinary and `const` configuration parameters.
fn configuration_parameters(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    for parameter in &body.declaration.configuration {
        // FN-18, ERR-9: report the first forbidden marker even if a
        // missing name kept the builder from assigning a passing mode.
        let forbidden = match parameter.passing {
            Passing::Ref => Some((parameter.modifiers[0].span, "`ref`")),
            Passing::Var => Some((parameter.modifiers[0].span, "`var`")),
            _ if parameter.policy == Policy::Pack => body
                .origin(parameter.at)
                .tokens
                .iter()
                .find(|(_, token)| token.is_ellipsis())
                .map(|(_, token)| (token.span, "a pack")),
            _ => parameter.name.as_ref().and_then(|token| {
                if token.is_ref() {
                    Some((token.span, "`ref`"))
                } else if token.is_var() {
                    Some((token.span, "`var`"))
                } else {
                    None
                }
            }),
        };
        let function = || {
            parameter
                .annotation
                .map(|ty| own(body, ty))
                .filter(|ty| {
                    is_type(body, *ty, |kind| {
                        matches!(kind, TypeConstructor::Function(_))
                    })
                })
                .map(|ty| (body.origin(ty.at).span, "a parameter that takes a function"))
        };
        if let Some((span, form)) = forbidden.or_else(function) {
            forbid_configuration(file, span, form, diagnostics);
        }
    }
    // An entry the list recovered, a pack's ellipsis among them, is judged
    // by the words it keeps (ERR-9).
    for entry in &body.declaration.recovered_configuration {
        if let Some((span, word)) = entry.forbidden {
            let form = match word {
                ForbiddenWord::Pack => "a pack",
                ForbiddenWord::Ref => "`ref`",
                ForbiddenWord::Var => "`var`",
            };
            forbid_configuration(file, span, form, diagnostics);
        }
    }
}

/// FN-18: reports the `form` of a configuration entry that none may take.
fn forbid_configuration(file: FileId, span: Span, form: &str, diagnostics: &mut Diagnostics) {
    diagnostics.emit(error(
        Category::FunctionKind,
        codes::PARAMETER_CONFIGURATION,
        Location::new(file, span),
        format!("a configuration parameter cannot be {form}"),
        "FN-18",
    ));
}

/// GEN-10: "`{n}`, `{n:*}`, and `{n:m}` mean exact, minimum, and
/// inclusive bounded arity." A range has its upper bound at least its
/// lower.
fn cardinalities(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    // Every cardinality written in the declaration, in written order:
    // the origins of written nodes stand in the owner's preorder. GEN-10
    // judges the bounds as written, wherever the range stands (a
    // parameter, a generic pack or a function type's parameter), and no
    // term holds a range.
    for cardinality in body
        .origins
        .iter()
        .filter(|origin| origin.is_written() && origin.form == WrittenForm::Cardinality)
    {
        let bounds: Vec<(&TokenSite, u64)> = cardinality
            .tokens
            .iter()
            .map(|(_, token)| token)
            .filter(|token| token.is_integer())
            .filter_map(|token| Some((token, decode_integer(&token.text).ok()?)))
            .collect();
        for (token, _) in bounds
            .iter()
            .filter(|(_, bound)| *bound == MAX_INTEGER_MAGNITUDE)
        {
            report_integer_range(file, token, diagnostics);
        }
        // `as_slice` lets the pattern say "exactly two".
        if let [(_, lower), (upper_token, upper)] = bounds.as_slice()
            && *lower < MAX_INTEGER_MAGNITUDE
            && *upper < MAX_INTEGER_MAGNITUDE
            && upper < lower
        {
            diagnostics.emit(error(
                Category::Type,
                codes::PACK_CARDINALITY,
                Location::new(file, upper_token.span),
                format!("a pack holds from {lower} to {upper}: the upper bound is below the lower"),
                "GEN-10",
            ));
        }
    }
}

/// LEX-7: "Minus is an operator, not part of a numeric literal.
/// Required literal range checks use the i64/f64 domains. Enum numbering
/// admits the full signed minimum."
///
/// The least `i64` is written as a minus before 2^63, so the lexer
/// admits a literal of that magnitude. It is in the domain only as the
/// operand of that minus; anywhere else it is rejected here. `roots` are
/// the roots of `body` whose terms are held to it.
fn integer_range(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    let roots: Vec<Use> = roots.into_iter().collect();
    // The literals written directly under a unary minus: its operand,
    // and any child the parser left it with beyond its grammar. A
    // literal in parentheses under one, `-(9223372036854775808)`, is
    // under the parentheses.
    let extras = extras(body);
    let mut under_minus = Vec::new();
    for reached in reached(body, roots.iter().copied()) {
        let site = body.term_site(reached.term);
        let Term::Apply {
            head:
                Head::Identity(crate::body::terms::CoreName::Unary(crate::hir::UnaryOperator::Negate)),
            inputs,
        } = body.term(reached.term)
        else {
            continue;
        };
        under_minus.extend(
            inputs
                .iter()
                .filter(|input| input.role == Role::Operand(Operand::Sole))
                .map(|input| input.value.at),
        );
        under_minus.extend(
            extras
                .get(&site)
                .into_iter()
                .flat_map(|rest| rest.iter().map(|kid| kid.at)),
        );
    }
    let magnitudes = written(body, roots).into_iter().filter_map(|written| {
        if !matches!(body.term(written.term), Term::Atom(Literal::Integer(_))) {
            return None;
        }
        // A literal the lexer rejected has been reported there.
        let (_, token) = body.origin(written.site).tokens.first()?;
        let least = token.is_integer() && decode_integer(&token.text) == Ok(MAX_INTEGER_MAGNITUDE);
        least.then_some((written.site, token))
    });
    for token in elsewhere(under_minus, magnitudes) {
        report_integer_range(file, token, diagnostics);
    }
}

/// Of `written`, each a place and what stands there, what stands at none of
/// `places`, in order. Each place is looked up, and not searched for.
fn elsewhere<P: Eq + Hash, T>(
    places: impl IntoIterator<Item = P>,
    written: impl IntoIterator<Item = (P, T)>,
) -> Vec<T> {
    let places: HashSet<P> = places.into_iter().collect();
    written
        .into_iter()
        .filter(|(place, _)| !places.contains(place))
        .map(|(_, found)| found)
        .collect()
}

/// LEX-7: report the magnitude reserved for the signed minimum.
fn report_integer_range(file: FileId, token: &TokenSite, diagnostics: &mut Diagnostics) {
    diagnostics.emit(
        error(
            Category::Parse,
            codes::NUMBER_INTEGER_RANGE,
            Location::new(file, token.span),
            format!("integer literal `{}` is outside the i64 domain", token.text),
            "LEX-7",
        )
        .with_note("it is an integer only directly under a minus: the least i64"),
    );
}

/// FN-8: "Packs have no defaults, cannot be const, and follow all fixed
/// parameters", and "`...{Fields}` captures the named ones ... where
/// `Fields` is a declared type pack."
fn packs(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    let at = |token: &TokenSite| Location::new(file, token.span);
    // The declaration's type packs: its generic parameters written
    // `...Name`.
    let type_packs: Vec<&str> = body
        .declaration
        .generics
        .iter()
        .filter(|generic| generic.policy == Policy::GenericPack)
        .filter_map(|generic| generic.parameter_name().map(|name| &*name.text))
        .collect();

    // The `...` of the first pack met, once one has been.
    let mut pack_seen: Option<&TokenSite> = None;
    // The name of the first parameter met that may be omitted, once one
    // has been.
    let mut omissible_seen: Option<&TokenSite> = None;
    for parameter in &body.declaration.parameters {
        let written = body.origin(parameter.at);
        let tokens = || written.tokens.iter().map(|(_, token)| token);
        let Some(name) = parameter.parameter_name() else {
            continue;
        };
        if parameter.policy != Policy::Pack {
            // A fixed parameter.
            if let Some(pack) = pack_seen {
                diagnostics.emit(
                    error(
                        Category::Type,
                        codes::PACK_ORDER,
                        at(name),
                        format!("parameter `{}` follows a pack", name.text),
                        "FN-8",
                    )
                    .with_related(at(pack), "the pack is here")
                    .with_note("packs follow all fixed parameters"),
                );
            }
            // UNIT-8: "A parameter that may be omitted follows every
            // parameter that may not." One may be omitted when it has
            // a default or its type is written `T?`. "A `var`
            // parameter is the exception: it is always given, whatever
            // its type".
            let var = parameter.passing == Passing::Var;
            let omissible = !var
                && (parameter.default.is_some()
                    || parameter.annotation.is_some_and(|ty| {
                        is_type(body, own(body, ty), |kind| {
                            kind == TypeConstructor::Nullable
                        })
                    }));
            match (omissible_seen, omissible) {
                (None, true) => omissible_seen = Some(name),
                (Some(earlier), false) => {
                    diagnostics.emit(
                        error(
                            Category::Type,
                            codes::DEFAULT_ORDER,
                            at(name),
                            format!(
                                "parameter `{}` may not be omitted, and follows `{}`, which may",
                                name.text, earlier.text
                            ),
                            "UNIT-8",
                        )
                        .with_related(at(earlier), "this one may be omitted")
                        .with_note(
                            "a parameter with a default or a type `T?` comes after the others",
                        ),
                    );
                }
                _ => {}
            }
            continue;
        }
        if parameter.passing == Passing::Const {
            diagnostics.emit(error(
                Category::Type,
                codes::PACK_CONST,
                at(&parameter.modifiers[0]),
                format!("pack `{}` cannot be const", name.text),
                "FN-8",
            ));
        }
        // LEX-17: the glued `>=` of `...T>=x` is the assignment as well.
        if parameter.default.is_some()
            && let Some(assign) = &parameter.assign
        {
            diagnostics.emit(error(
                Category::Type,
                codes::PACK_DEFAULT,
                at(assign),
                format!("pack `{}` cannot have a default", name.text),
                "FN-8",
            ));
        }
        // `...{Fields}`: what is in the braces is a declared type pack,
        // by its bare name.
        if let Some(named) = parameter
            .annotation
            .map(|ty| own(body, ty))
            .filter(|ty| is_type(body, *ty, |kind| kind == TypeConstructor::Pack))
        {
            let inner = element(body, named);
            let payload = inner
                .filter(|ty| is_type(body, *ty, |kind| kind == TypeConstructor::Endpoint))
                .and_then(|ty| first_operand(body, ty));
            let pack_name = payload
                .or(inner)
                .and_then(|inner| bare_type_name(body, inner))
                .filter(|name| type_packs.contains(name));
            if pack_name.is_none() {
                let place = match inner {
                    Some(inner) => body.origin(inner.at).span,
                    None => body.origin(named.at).span,
                };
                diagnostics.emit(
                    error(
                        Category::Type,
                        codes::PACK_UNDECLARED,
                        Location::new(file, place),
                        format!(
                            "named pack `{}` does not name a type pack of its declaration",
                            name.text
                        ),
                        "FN-8",
                    )
                    .with_note("declare one among the generic parameters: `<...Fields>`"),
                );
            }
        }
        // FN-8: keep the first ellipsis for the related report.
        if pack_seen.is_none() {
            pack_seen = tokens().find(|token| token.is_ellipsis());
        }
    }
}

/// What is written first in a pack's braces: the element type, `{T}` of
/// `...{T for f}`, or where none is written, the `for` clause.
fn element(body: &OwnerBody, pack: Use) -> Option<Use> {
    let Term::Apply { inputs, .. } = body.term(pack.term) else {
        return None;
    };
    inputs
        .iter()
        .map(|input| input.value)
        .find(|value| body.origin(value.at).is_written())
}

/// True where the type `ty` is the application of a type constructor
/// `kind` accepts.
fn is_type(body: &OwnerBody, ty: Use, kind: impl Fn(TypeConstructor) -> bool) -> bool {
    matches!(
        body.term(ty.term),
        Term::Apply { head: Head::Primitive(Primitive::Type(constructor)), .. }
            if kind(*constructor)
    )
}

/// The first operand written in a type constructor, `T` of
/// `endpoint<T>`.
fn first_operand(body: &OwnerBody, ty: Use) -> Option<Use> {
    let Term::Apply { inputs, .. } = body.term(own(body, ty).term) else {
        return None;
    };
    inputs.first().map(|input| input.value)
}

/// The name a named type writes when it is one bare name, with neither
/// a qualifier nor generic arguments: `Fields`.
fn bare_type_name(body: &OwnerBody, ty: Use) -> Option<&str> {
    let Term::Ref(crate::body::terms::NameKey::Lexical(path)) = body.term(ty.term) else {
        return None;
    };
    match path.as_slice() {
        [name] if name.is_identifier() => Some(&name.text),
        _ => None,
    }
}

/// NATIVE-3: "Start/stop hooks require when and are unique. A native
/// const implementation stays value-level and admits no temporal
/// lifecycle hooks."
fn hooks(
    body: &OwnerBody,
    file: FileId,
    role: CallableRole,
    name: &str,
    diagnostics: &mut Diagnostics,
) {
    let Some(contract) = body.root(Slot::Contract) else {
        return;
    };
    // Each hook's keyword: `start`, `when` or `stop`.
    let hooks = native_hooks(body);
    let at = |token: &TokenSite| Location::new(file, token.span);

    if role == CallableRole::Value {
        for (_, hook) in &hooks {
            diagnostics.emit(error(
                Category::Phase,
                codes::NATIVE_CONST_HOOK,
                at(hook),
                format!("a native const implementation has no `{}` hook", hook.text),
                "NATIVE-3",
            ));
        }
        return;
    }

    let has_when = hooks.iter().any(|(kind, _)| *kind == Hook::When);
    for statement in written(body, Some(contract)) {
        let Term::Apply {
            head: Head::Primitive(Primitive::Capability),
            inputs,
        } = body.term(statement.term)
        else {
            continue;
        };
        let Some((_, inject)) = body.origin(statement.site).tokens.first() else {
            continue;
        };
        let mut needs_when = false;
        // The lowering gives each injected name its own binder. Other
        // inputs are configuration and do not name injected capabilities.
        let capabilities = inputs
            .iter()
            .filter_map(|input| match body.term(input.value.term) {
                Term::Bind { binder } if binder.policy == Policy::Inject => binder.name.as_ref(),
                _ => None,
            });
        for capability in capabilities {
            // TIME-7: a native node has the same result contract as an HGL node.
            let kind = Injectable::of(&capability.text);
            if kind == Injectable::Out && body.root(Slot::Result).is_none() {
                crate::phases::out_without_result(at(capability), name, diagnostics);
            }
            needs_when |= !matches!(
                kind,
                Injectable::GlobalState | Injectable::RunConfig | Injectable::Unknown
            );
        }
        // NATIVE-3, FN-2: without `when` the contract denotes a graph.
        if !has_when && needs_when {
            diagnostics.emit(crate::local_error(
                Category::Phase,
                codes::local::NATIVE_INJECT_WITHOUT_WHEN,
                at(inject),
                "this injection needs a `when` hook".to_string(),
                "NATIVE-3",
            ));
        }
    }
    for kind in [Hook::Start, Hook::Stop] {
        let mut of_kind = hooks
            .iter()
            .filter_map(|(hook, word)| (*hook == kind).then_some(*word));
        let Some(first) = of_kind.next() else {
            continue;
        };
        if !has_when {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::NATIVE_HOOK_WITHOUT_WHEN,
                    at(first),
                    format!("`{}` needs a `when` hook", first.text),
                    "NATIVE-3",
                )
                .with_note("an implementation with no `when;` denotes a graph, which has no hooks"),
            );
        }
        for later in of_kind {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::NATIVE_DUPLICATE_HOOK,
                    at(later),
                    format!("a second `{}` hook", later.text),
                    "NATIVE-3",
                )
                .with_related(at(first), "the first is here"),
            );
        }
    }
}

/// LEX-7 (#1529): with many least integers, each under a minus of its own, a
/// literal is compared with a few of the operands and not with all of them.
#[test]
fn least_integers_are_compared_with_few_operands() {
    use std::cell::Cell;
    use std::hash::Hasher;

    /// A place that counts the comparisons made with it.
    struct Place<'a>(usize, &'a Cell<usize>);
    impl PartialEq for Place<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.1.set(self.1.get() + 1);
            self.0 == other.0
        }
    }
    impl Eq for Place<'_> {}
    impl Hash for Place<'_> {
        fn hash<H: Hasher>(&self, state: &mut H) {
            self.0.hash(state);
        }
    }

    const OPERANDS: usize = 1000;
    let examined = Cell::new(0);
    let place = |at| Place(at, &examined);
    // The last two literals are under no minus.
    let found = elsewhere(
        (0..OPERANDS).map(place),
        (0..OPERANDS + 2).map(|at| (place(at), at)),
    );
    assert_eq!(found, [OPERANDS, OPERANDS + 1]);
    // A table compares a place with itself, and now and then with one whose
    // hash is like its own. A search would make half a million comparisons.
    let examined = examined.get();
    assert!(examined >= OPERANDS, "{examined}");
    assert!(examined <= 8 * OPERANDS, "{examined}");
}
