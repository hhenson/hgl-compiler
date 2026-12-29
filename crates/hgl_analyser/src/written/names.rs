//! SDOC-4 name sites in a retained header. Origins own their direct
//! tokens, so merge those tokens in byte order before grouping paths.

use std::collections::HashSet;

use hgl_source::Span;

use super::{Name, NameClass, OriginId, OwnerBody, Term, TokenRole, WrittenForm};
use crate::body::{OwnerId, TokenSite};
use crate::hir::{self, Callee, ExprKind};
use crate::{Declaration, Program};

/// EXPR-9, TYPE-5: use the existing typed reading of constants and
/// defaults to distinguish a struct construction from a dictionary.
pub(super) fn constructions(
    program: &Program,
    owner: OwnerId,
    decl: &Declaration,
) -> HashSet<Span> {
    let mut spans = HashSet::new();
    let Some(module) = program.module_of(owner) else {
        return spans;
    };
    // Test helpers need not be in the module's declaration scope.
    let index = module
        .scope
        .get(&decl.name)
        .into_iter()
        .flatten()
        .copied()
        .find(|&index| module.declarations[index].owner == Some(owner))
        .or_else(|| {
            module
                .declarations
                .iter()
                .position(|d| d.owner == Some(owner))
        });
    let Some(index) = index else {
        return spans;
    };
    let constant = module.constants.get(index).and_then(Option::as_ref);
    let defaults = module.defaults.get(index).into_iter().flatten().flatten();
    let mut visit = |expr: &hir::Expr| collect_constructions(expr, &mut spans);
    for value in constant
        .into_iter()
        .chain(defaults)
        .filter(|v| decl.declares_default(v))
    {
        value.value.walk(&mut visit);
        // Direct anonymous calls keep their checked bodies separately
        // for UNIT-8. Only visit calls written within this initializer.
        let at = value.value.at;
        for call in &module.direct_anonymous {
            if call.at.file == at.file
                && at.span.start <= call.at.span.start
                && call.at.span.end <= at.span.end
            {
                hir::walk_statements(&call.statements, &mut visit);
            }
        }
    }
    spans
}

// FN-14, FN-17: the expression walk visits a call or static callback
// but leaves its anonymous body's statements to the callee.
fn collect_constructions(expr: &hir::Expr, spans: &mut HashSet<Span>) {
    let callee = match &expr.kind {
        ExprKind::Construct { .. } => {
            spans.insert(expr.at.span);
            return;
        }
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        ExprKind::Call { callee, .. } => callee,
        _ => return,
    };
    if let Callee::Anonymous(function) = callee {
        hir::walk_statements(&function.body.statements, &mut |inner| {
            collect_constructions(inner, spans);
        });
    }
}

/// The SDOC-4 header, from its first token up to the first excluded byte,
/// for a view that asks for no names.
pub(super) fn span(body: &OwnerBody, at: OriginId, end: u32) -> Span {
    let start = body
        .written_subtree(at)
        .take_while(|(_, origin)| origin.span.start < end)
        .flat_map(|(_, origin)| origin.tokens.iter())
        .map(|(_, token)| token.span.start)
        .min()
        .map_or(end, |start| start.min(end));
    Span::new(start, end)
}

/// The span [`span`] gives, and the SDOC-4 name sites in it.
pub(super) fn header(
    body: &OwnerBody,
    at: OriginId,
    binding: Span,
    end: u32,
    constructs: &dyn Fn(Span) -> bool,
) -> (Span, Vec<Name>) {
    let mut tokens = Vec::new();
    let bindings = Bindings::header(body, at, end);
    let mut fields = HashSet::new();
    for (id, origin) in body
        .written_subtree(at)
        .take_while(|(_, origin)| origin.span.start < end)
    {
        // Only the direct pairs of these braces name fields. A nested
        // keyed collection has its own EXPR-9 interpretation.
        if origin.form == WrittenForm::Keyed
            && constructs(origin.span)
            && let Some(used) = body.use_at(id)
            && let Term::Apply { inputs, .. } = body.term(used.term)
        {
            fields.extend(
                inputs
                    .iter()
                    .map(|input| body.origin(input.at))
                    .filter(|entry| entry.form == WrittenForm::SequencePair)
                    .map(|entry| entry.span.start),
            );
        }
        tokens.extend(
            origin
                .tokens
                .iter()
                .take_while(|(_, token)| token.span.start < end),
        );
    }
    tokens.sort_unstable_by_key(|(_, token)| token.span.start);
    let start = tokens.first().map_or(end, |(_, token)| token.span.start);
    let mut names = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let (role, first) = tokens[index];
        if !first.is_identifier() {
            index += 1;
            continue;
        }
        let mut after = index + 1;
        while after + 1 < tokens.len()
            && matches!(tokens[after].0, TokenRole::Qualifier | TokenRole::Dot)
            && tokens[after + 1].1.is_identifier()
        {
            after += 2;
        }
        // Members, argument labels and struct fields keep their roles
        // even when they share a local spelling. An EXPR-9 dictionary
        // key can refer to a local despite the following colon.
        // LEX-10: a contextual word the builder read as a keyword, the
        // `expect` that opens an FN-20 line, refers to nothing: it stays
        // plain, as a name kept to this header is.
        let class = if first.span == binding
            || bindings.sites.contains(&first.span)
            || *role == TokenRole::Keyword
        {
            NameClass::Binder
        } else if index > 0 && tokens[index - 1].0 == TokenRole::Dot {
            NameClass::Member
        } else if *role == TokenRole::Label || fields.contains(&first.span.start) {
            NameClass::Label
        } else if bindings.is_local(first) {
            NameClass::Binder
        } else if tokens
            .get(after)
            .is_some_and(|(_, next)| next.is_colon() && !bindings.separators.contains(&next.span))
        {
            NameClass::Label
        } else {
            NameClass::Reference
        };
        names.push(Name {
            span: Span::new(first.span.start, tokens[after - 1].1.span.end),
            parts: tokens[index..after]
                .iter()
                .map(|(_, token)| token.span)
                .collect(),
            class,
        });
        index = after;
    }
    (Span::new(start, end), names)
}

#[derive(Default)]
struct Bindings<'a> {
    sites: HashSet<Span>,
    locals: HashSet<&'a str>,
    scoped: Vec<(&'a str, Span)>,
    separators: HashSet<Span>,
}

impl<'a> Bindings<'a> {
    fn header(body: &'a OwnerBody, at: OriginId, end: u32) -> Self {
        let mut bindings = Self::default();
        if at == body.at {
            let descriptor = &body.declaration;
            bindings.sites.extend(
                descriptor
                    .generics
                    .iter()
                    .chain(&descriptor.configuration)
                    .chain(&descriptor.parameters)
                    .filter_map(|binder| binder.parameter_name().map(|name| name.span)),
            );
        }
        // SDOC-4 follows the original scopes in the lossless prefix. The
        // selected GEN-14 preorder can shorten an arrow at a comma without
        // changing the tokens of the header.
        for index in at.index()..body.primary {
            if body.origins[index].span.start >= end {
                break;
            }
            bindings.collect(body, OriginId(index as u32));
        }
        bindings
    }

    fn is_local(&self, token: &TokenSite) -> bool {
        self.locals.contains(token.text.as_ref())
            || self.scoped.iter().any(|&(name, scope)| {
                name == token.text.as_ref()
                    && scope.start <= token.span.start
                    && token.span.end <= scope.end
            })
    }

    fn collect(&mut self, body: &'a OwnerBody, id: OriginId) {
        use WrittenForm as F;
        let origin = body.origin(id);
        let pair = origin
            .tokens
            .iter()
            .any(|(role, _)| *role == TokenRole::Comma);
        let pattern = origin
            .tokens
            .iter()
            .map(|(_, token)| token)
            .filter(|token| token.is_identifier());
        match origin.form {
            // EXPR-3, CTRL-12, FN-19: keep these spellings plain throughout
            // the header, including both names of a dictionary iteration.
            F::LocalDecl | F::For | F::PackComprehension => {
                let count = if origin.form == F::For && pair { 2 } else { 1 };
                for name in pattern.take(count) {
                    self.sites.insert(name.span);
                    self.locals.insert(&name.text);
                }
            }
            // EXPR-17: the pattern scopes only the entry. The colon after
            // the iterable is a separator, so its last name can still link.
            F::ListComprehension => {
                if let Some((_, colon)) = origin.tokens.iter().find(|(_, token)| token.is_colon()) {
                    self.separators.insert(colon.span);
                    let entry = Span::new(colon.span.end, origin.span.end);
                    for name in pattern.take(if pair { 2 } else { 1 }) {
                        self.bind(name, entry);
                    }
                }
            }
            // FN-14: include captured uses in nested closures, and stop at
            // the end of this lambda's body.
            F::Fn => {
                if let Some(used) = body.use_at(id)
                    && let Term::Lambda {
                        params,
                        body: region,
                        ..
                    } = body.term(used.term)
                {
                    for name in params.iter().filter_map(|param| param.parameter_name()) {
                        self.bind(name, body.origin(region.at).span);
                    }
                }
            }
            _ => {}
        }
    }

    fn bind(&mut self, name: &'a TokenSite, scope: Span) {
        self.sites.insert(name.span);
        self.scoped.push((&name.text, scope));
    }
}
