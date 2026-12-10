//! Says what the body of each temporal function describes: composition
//! or runtime (FN-2).
//!
//! > An ordinary temporal body with no node-only construct describes
//! > composition: the function is a graph. `state`, `cache`, `inject`,
//! > `start`, `when`, `stop`, or `yield` classifies that complete body
//! > as runtime: the function is a node. Classification precedes phase
//! > checking, even if the trigger occurs in an invalid nested position.
//!
//! So [`classify`] looks only at which constructs a body holds,
//! wherever it holds them, and reports nothing.
//! Native temporal implementation contracts retain their NATIVE-3 phase
//! from the `when;` marker; their contract validation stays in `forms`.
//!
//! [`check`] then holds each body to the shape its phase has (FN-2):
//!
//! > A node's body is its `state`, `cache`, and `inject` declarations
//! > and then its `start`, `when`, and `stop` hooks, and nothing else.
//!
//! What a hook or a graph admits inside is for the passes that read the
//! bodies.
//!
//! It reads the body tree (`crate::body`, slice 3 of #1254): a body's
//! constructs are the terms its roots reach, each at the origin of the
//! node it was written as, and a statement of the body itself is a step
//! of its region. An anonymous function's terms are reached through its
//! lambda (FN-14).

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_lexer::literal::decode_string;
use hgl_source::FileId;

use crate::body::walk::{Written, extras, own, roots, written, written_short_of};
use crate::body::{
    BodyStore, OriginId, OwnerBody, Slot, Term, TokenSite, Use, WrittenForm,
    terms::{Operand, Role as InputRole},
};
use crate::program::{Declaration, DeclarationKind, Module, Phase, Program, RUN_CONFIG, Role};
use crate::types::Detail;
use crate::{codes, error};

/// Fills in [`crate::Module::phases`], and which declarations are
/// sources, for every module of the program.
pub(crate) fn classify(program: &mut Program, store: &BodyStore) {
    for module in &mut program.modules {
        module.phases = module
            .declarations
            .iter()
            .map(|declaration| phase_of(store, declaration))
            .collect();
        module.sources = module
            .declarations
            .iter()
            .map(|declaration| source(store, declaration))
            .collect();
    }
}

/// What a temporal HGL body or native implementation contract describes.
fn phase_of(store: &BodyStore, declaration: &Declaration) -> Option<Phase> {
    let body = store.owner(declaration.owner?);
    match declaration.kind {
        DeclarationKind::Function(Role::Temporal)
        | DeclarationKind::Implementation(Role::Temporal, _) => {}
        DeclarationKind::NativeImplementation(Role::Temporal)
        | DeclarationKind::NativeCandidateImplementation(Role::Temporal) => {
            // NATIVE-3: `{}` denotes a graph and `{ when; }` a node.
            // Native markers are contracts, not HGL runtime statements.
            body.root(Slot::Contract)?;
            let node = crate::forms::native_hooks(body)
                .iter()
                .any(|keyword| keyword.is_when());
            return Some(if node { Phase::Node } else { Phase::Graph });
        }
        _ => return None,
    }
    // FN-3: "Iteration and conditionals follow the containing phase.
    // They do not alone classify a body as runtime." Only these do, in
    // any position: every construct the body's roots reach.
    //
    // FN-2: "`state`, `cache`, `start`, `when`, `stop`, `yield`, or an
    // `inject` of any capability but `global_state` classifies that
    // complete body as runtime ... A graph may inject `global_state`
    // (FN-9)."
    let runtime = own_constructs(body, roots(body)).iter().any(|construct| {
        match body.origin(construct.site).form {
            WrittenForm::StateDecl
            | WrittenForm::CacheDecl
            | WrittenForm::LifecycleBlock
            | WrittenForm::When
            | WrittenForm::Yield => true,
            WrittenForm::InjectDecl => {
                names(body, construct.site).any(|name| &*name.text != "global_state")
            }
            _ => false,
        }
    });
    Some(if runtime { Phase::Node } else { Phase::Graph })
}

/// The written constructs `roots` reach in a function or test's own
/// body, in written order. An anonymous function (FN-14) has a body of
/// its own, and a test's named helper (TST-1) is an owner of its own.
/// So is a named function the parser recovered inside the body, a
/// helper written after a test's statements say: the walk stops at it
/// and goes on with what follows.
fn own_constructs(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Written> {
    written_short_of(body, roots, |form| form == WrittenForm::FnDecl)
        .into_iter()
        .filter(|construct| !construct.in_lambda)
        .collect()
}

/// The written constructs of a test's own body and of the declarations
/// written in it, each with the body that holds it, in written order.
/// TST-1: a test-local declaration is an owner of its own; what a local
/// constant's initializer or a local struct's field default holds is
/// the test's to judge (TST-3, RUN-6). A named helper function (TST-1)
/// and an anonymous function (FN-14) have bodies of their own.
fn test_constructs<'a>(store: &'a BodyStore, test: &'a OwnerBody) -> Vec<(&'a OwnerBody, Written)> {
    fn collect<'a>(
        store: &'a BodyStore,
        body: &'a OwnerBody,
        found: &mut Vec<(&'a OwnerBody, Written)>,
    ) {
        found.extend(
            own_constructs(body, roots(body))
                .into_iter()
                .map(|construct| (body, construct)),
        );
        for &child in &body.children {
            let child = store.owner(child);
            if child.origin(child.at).form != WrittenForm::FnDecl {
                collect(store, child, found);
            }
        }
    }
    let mut found = Vec::new();
    collect(store, test, &mut found);
    // Every owner of a file numbers its origins in the one preorder of
    // that file, so the order holds across a test and its declarations.
    found.sort_by_key(|(body, construct)| body.origin(construct.site).source_order);
    found
}

/// True for a source: a temporal function whose own body has a `yield`
/// (SOURCE-1). A `yield` in an anonymous function inside it is that
/// function's.
fn source(store: &BodyStore, declaration: &Declaration) -> bool {
    let Some(owner) = declaration.owner else {
        return false;
    };
    let body = store.owner(owner);
    own_constructs(body, roots(body))
        .iter()
        .any(|construct| body.origin(construct.site).form == WrittenForm::Yield)
}

/// True where `declaration` is a source (SOURCE-1), for a reader that
/// holds a declaration of `program` or a stand-in for a test, a run or a
/// store statement, which has its owner's body.
pub(crate) fn is_source(program: &Program, declaration: &Declaration) -> bool {
    program
        .body_tree
        .as_ref()
        .is_some_and(|tree| source(&tree.store, declaration))
}

/// True for a construct only a node's body holds, one of its
/// declarations or one of its hooks. `yield` is a source's, which has
/// a shape of its own (SOURCE-1).
fn is_node_construct(form: WrittenForm) -> bool {
    is_declaration(form) || is_hook(form)
}

/// `state`, `cache`, `inject`.
fn is_declaration(form: WrittenForm) -> bool {
    matches!(
        form,
        WrittenForm::StateDecl | WrittenForm::CacheDecl | WrittenForm::InjectDecl
    )
}

/// `start`, `when`, `stop`.
fn is_hook(form: WrittenForm) -> bool {
    matches!(form, WrittenForm::LifecycleBlock | WrittenForm::When)
}

/// The keyword a construct begins with, and where it is written.
fn keyword(body: &OwnerBody, site: OriginId, file: FileId) -> Option<(&TokenSite, Location)> {
    let (_, token) = body.origin(site).tokens.first()?;
    Some((token, Location::new(file, token.span)))
}

/// The names an `inject` writes.
fn names(body: &OwnerBody, site: OriginId) -> impl Iterator<Item = &TokenSite> {
    body.origin(site)
        .tokens
        .iter()
        .map(|(_, token)| token)
        .filter(|token| token.is_identifier())
}

/// The statements of a body's block, each by the use of its own node,
/// in written order; none where the body is no block (an arrow body, or
/// none written).
fn statements(body: &OwnerBody) -> Option<Vec<Use>> {
    let root = own(body, body.root(Slot::Body)?);
    if body.origin(root.at).form != WrittenForm::Block {
        return None;
    }
    let Term::Region { steps, tail } = body.term(root.term) else {
        return None;
    };
    Some(
        steps
            .iter()
            .chain(tail)
            .map(|step| own(body, *step))
            .collect(),
    )
}

/// Holds the body of every function of the program to the shape its
/// phase has.
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (index, declaration) in module.declarations.iter().enumerate() {
            let file = module.files[declaration.file].file;
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            // Native value implementations state their contract in the
            // body (NATIVE-3, NATIVE-5).
            let value_function = matches!(
                declaration.kind,
                DeclarationKind::Function(Role::Value)
                    | DeclarationKind::Implementation(Role::Value, _)
                    | DeclarationKind::NativeImplementation(Role::Value)
                    | DeclarationKind::NativeCandidateImplementation(Role::Value)
            );
            if value_function {
                in_value_function(declaration, body, file, diagnostics);
            }
            yield_placement(body, roots(body), file, value_function, diagnostics);
            // NATIVE-3 contracts have their own hook/inject validation in
            // forms::hooks; their markers are no ordinary HGL node body.
            if module.phases.get(index) == Some(&Some(Phase::Node))
                && body.origin(body.at).form != WrittenForm::NativeFnDecl
            {
                let outputless = matches!(
                    module.details.get(index),
                    Some(Detail::Callable(signature)) if signature.result.is_none()
                );
                node_body(
                    declaration,
                    (body, module.is_source(index)),
                    file,
                    outputless,
                    diagnostics,
                );
                in_anonymous_function(declaration, body, file, diagnostics);
            }
            in_function(body, file, diagnostics);
        }
        for test in &module.tests {
            let file = module.files[test.file].file;
            let body = store.owner(test.owner);
            let constructs = test_constructs(store, body);
            test_body(&constructs, file, module, diagnostics);
            // The test's statements: its block's.
            yield_placement(body, body.root(Slot::Body), file, false, diagnostics);
            in_test(body, &constructs, test.integration, file, diagnostics);
        }
        for (owner, file) in module
            .run
            .iter()
            .map(|run| (run.owner, run.file))
            .chain(module.store.iter().map(|store| (store.owner, store.file)))
        {
            let body = store.owner(owner);
            yield_placement(
                body,
                roots(body),
                module.files[file].file,
                false,
                diagnostics,
            );
        }
    }
}

/// SOURCE-1 reserves `yield` for a temporal source. An anonymous
/// function has its own body (FN-14) and never inherits that role, even
/// inside a source. A value function also cannot yield (FN-1, FN-2).
/// Direct yields in a source or a test keep their own phase checks.
fn yield_placement(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    file: FileId,
    value_function: bool,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots) {
        if body.origin(construct.site).form != WrittenForm::Yield {
            continue;
        }
        let (context, rule) = if construct.in_lambda {
            ("an anonymous function", "SOURCE-1")
        } else if value_function {
            ("a value function", "FN-1")
        } else {
            continue;
        };
        if let Some((_, at)) = keyword(body, construct.site, file) {
            diagnostics.emit(error(
                Category::Phase,
                codes::YIELD_OUTSIDE_SOURCE,
                at,
                format!("`yield` belongs to a source, and this one is inside {context}"),
                rule,
            ));
        }
    }
}

/// True for an `inject` of `run_config` alone, which RUN-6 places
/// (`inject.position`), and no other rule judges.
fn injects_run_config_alone(body: &OwnerBody, site: OriginId) -> bool {
    let mut names = names(body, site).peekable();
    names.peek().is_some() && names.all(|name| &*name.text == RUN_CONFIG)
}

/// Each `run_config` an `inject` among `constructs` names, with the body
/// that holds it and where it is written. The constructs are a body's
/// own, and not an anonymous function's, which injects nothing (FN-9).
fn run_config_injections<'a>(
    constructs: impl IntoIterator<Item = (&'a OwnerBody, Written)>,
    file: FileId,
) -> Vec<(&'a OwnerBody, OriginId, Location)> {
    constructs
        .into_iter()
        .filter(|(body, construct)| body.origin(construct.site).form == WrittenForm::InjectDecl)
        .flat_map(|(body, construct)| {
            names(body, construct.site)
                .filter(|name| &*name.text == RUN_CONFIG)
                .map(move |name| (body, construct.site, Location::new(file, name.span)))
        })
        .collect()
}

/// RUN-6: "An application injects `run_config`, and so does an
/// integration test (TST-17) ... A test that is no integration test
/// does not, and neither does a function: one that needs a bound of the
/// run takes it as a `const` argument." So an `inject run_config` in a
/// function's body rejects, at the name (`inject.position`).
fn in_function(body: &OwnerBody, file: FileId, diagnostics: &mut Diagnostics) {
    let constructs = own_constructs(body, roots(body));
    for (_, _, at) in run_config_injections(constructs.into_iter().map(|c| (body, c)), file) {
        diagnostics.emit(
            error(
                Category::Injectable,
                codes::INJECT_POSITION,
                at,
                "a function does not inject `run_config`: it is an application's and an \
                 integration test's"
                    .to_string(),
                "RUN-6",
            )
            .with_note("a function that needs a bound of the run takes it as a `const` argument"),
        );
    }
}

/// RUN-6 and TST-17 for a test's `inject run_config`: "An integration
/// test may inject `run_config`, before its other statements", and "A
/// test that is no integration test does not". Each that has no place
/// there rejects, at the name (`inject.position`): in a test that is no
/// integration test, and in one that is, after another statement or
/// inside one, a local declaration's included (`test_constructs`).
fn in_test(
    body: &OwnerBody,
    constructs: &[(&OwnerBody, Written)],
    integration: bool,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    // The test's leading `inject` statements, which come before its
    // other statements. Its declarations are owners of their own, and
    // no statements of its block.
    let leading: Vec<OriginId> = statements(body)
        .unwrap_or_default()
        .into_iter()
        .map(|statement| statement.at)
        .take_while(|&statement| body.origin(statement).form == WrittenForm::InjectDecl)
        .collect();
    for (holder, statement, at) in run_config_injections(constructs.iter().copied(), file) {
        // `std::ptr::eq`: the inject is the test's own, not a local
        // declaration's, whose origins are numbered afresh.
        if integration && std::ptr::eq(holder, body) && leading.contains(&statement) {
            continue;
        }
        let message = if integration {
            "an integration test injects `run_config` before its other statements"
        } else {
            "a test that is no integration test does not inject `run_config`: its evals give \
             their configuration in braces"
        };
        diagnostics.emit(
            error(
                Category::Injectable,
                codes::INJECT_POSITION,
                at,
                message.to_string(),
                "RUN-6",
            )
            .with_note("`eval{length: 4s} target(...)` gives an eval its configuration"),
        );
    }
}

/// FN-1: "A `const fn` is a value function." It has no state and no
/// hooks: each of those in one is rejected, at its keyword. FN-9:
/// "Capabilities belong to nodes ... A value function has none. A
/// value it needs from one, the evaluation time say, is its argument",
/// so an `inject` in one is rejected as they are.
fn in_value_function(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots(body)) {
        let form = body.origin(construct.site).form;
        // RUN-6 places `inject run_config` (`in_function`).
        if !is_node_construct(form)
            || (form == WrittenForm::InjectDecl && injects_run_config_alone(body, construct.site))
        {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        let diagnostic = if form == WrittenForm::InjectDecl {
            error(
                Category::Phase,
                codes::NODE_IN_VALUE_FUNCTION,
                at,
                format!(
                    "`inject` is a node's, and `{}` is a `const fn`: a value function has no \
                     capability",
                    declaration.name
                ),
                "FN-9",
            )
            .with_note(
                "pass what it needs as an argument: the node reads `clock.evaluation_time` \
                 and gives it to the function",
            )
        } else {
            error(
                Category::Phase,
                codes::NODE_IN_VALUE_FUNCTION,
                at,
                format!(
                    "`{}` is a node's, and `{}` is a `const fn`: a value function has no state \
                     and no hooks",
                    word.text, declaration.name
                ),
                "FN-1",
            )
        };
        diagnostics.emit(diagnostic);
    }
}

/// An anonymous function written in a node is value code: a hook
/// "calls only value functions" (FN-3), so it can be called from
/// nowhere else. It has no state and no hooks, and no capability
/// (FN-9: "A value function has none"), as a `const fn` has none.
///
/// One written in a graph is not judged here: what it may be there is
/// not stated.
fn in_anonymous_function(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    for construct in written(body, roots(body)) {
        let form = body.origin(construct.site).form;
        if !is_node_construct(form) || !construct.in_lambda {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        let (what, rule) = if form == WrittenForm::InjectDecl {
            ("no capability", "FN-9")
        } else {
            ("no state and no hooks", "FN-3")
        };
        diagnostics.emit(error(
            Category::Phase,
            codes::NODE_IN_VALUE_FUNCTION,
            at,
            format!(
                "`{}` is a node's, and this anonymous function is called from the hooks of \
                 `{}`: a value function has {what}",
                word.text, declaration.name
            ),
            rule,
        ));
    }
}

/// The block of a named test. TST-3: "A test is a composition-phase
/// block with assertions. It cannot itself declare state/cache, inject,
/// lifecycle hooks, when, yield, or return." TST-10: "`assert
/// raises(\"code\")` requires one literal catalogued execution code."
///
/// What an anonymous function or a named helper in a test holds is that
/// function's, and not the test's own; what a local constant or struct
/// holds is the test's (`test_constructs`).
fn test_body(
    constructs: &[(&OwnerBody, Written)],
    file: FileId,
    module: &Module,
    diagnostics: &mut Diagnostics,
) {
    for &(body, construct) in constructs {
        match body.origin(construct.site).form {
            // TST-3: "an integration test injects `run_config`, and no
            // other capability (TST-17)". Where it has a place is RUN-6's
            // to say (`in_test`).
            WrittenForm::InjectDecl if injects_run_config_alone(body, construct.site) => {}
            WrittenForm::StateDecl
            | WrittenForm::CacheDecl
            | WrittenForm::InjectDecl
            | WrittenForm::LifecycleBlock
            | WrittenForm::When
            | WrittenForm::Yield
            | WrittenForm::Return => {
                let Some((word, at)) = keyword(body, construct.site, file) else {
                    continue;
                };
                diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::TEST_STATEMENT_PHASE,
                        at,
                        format!(
                            "`{}` has no place in a test: a test is a composition block with \
                             assertions",
                            word.text
                        ),
                        "TST-3",
                    )
                    .with_note("what a test runs is a function it names in `eval`"),
                );
            }
            WrittenForm::RaisesAssertion => raises_code(body, construct, file, module, diagnostics),
            _ => {}
        }
    }
}

/// TST-10: "`assert raises(\"code\")` requires one string literal that is
/// an accepted code of the test's module (ERR-16)". The argument is a
/// string literal, written out, whose value the module accepts.
fn raises_code(
    body: &OwnerBody,
    assertion: Written,
    file: FileId,
    module: &Module,
    diagnostics: &mut Diagnostics,
) {
    let Term::Apply { inputs, .. } = body.term(assertion.term) else {
        return;
    };
    // What stands between the parentheses: every child written but the
    // block, in written order, those the grammar has no place for last.
    let extras = extras(body);
    let arguments: Vec<Use> = inputs
        .iter()
        .filter(|input| {
            matches!(
                input.role,
                InputRole::Operand(Operand::Code) | InputRole::Operand(Operand::Body)
            )
        })
        .map(|input| input.value)
        .chain(
            extras
                .get(&assertion.site)
                .into_iter()
                .flat_map(|rest| rest.iter().copied()),
        )
        .map(|argument| own(body, argument))
        .filter(|argument| {
            let origin = body.origin(argument.at);
            origin.written && origin.form != WrittenForm::Block
        })
        .collect();
    let Some(first) = arguments.first() else {
        // The parser already reported a missing argument.
        return;
    };
    let code = match arguments.as_slice() {
        [literal]
            if matches!(
                body.origin(literal.at).form,
                WrittenForm::String | WrittenForm::TextBlock
            ) =>
        {
            body.origin(literal.at)
                .tokens
                .first()
                .filter(|(_, token)| token.is_string())
                .and_then(|(_, token)| decode_string(&token.text).ok())
        }
        _ => None,
    };
    if code
        .as_deref()
        .is_some_and(|code| module.accepts_code(code))
    {
        return;
    }
    let message = match &code {
        Some(code) => format!("`{code}` is no accepted code of this module"),
        None => "`raises` names one execution code, as a string literal".to_string(),
    };
    diagnostics.emit(
        error(
            Category::Type,
            codes::TEST_RAISES_CODE,
            Location::new(file, body.origin(first.at).span),
            message,
            "TST-10",
        )
        .with_note(
            "a module accepts the catalogue's execution codes, such as `value.missing_key`, \
             the codes of its `errors` block, and those of the modules it imports",
        ),
    );
}

/// The body of a source (SOURCE-1): "A temporal `fn` whose body has a
/// `yield` is a source: a node that produces its output and has no
/// temporal parameters. It injects `clock`, `logger`, and
/// `global_state`, and not `out`, `scheduler`, or `alarm` ... A source
/// with no declaration and no hook has a body of statements, `yield`
/// among them. One with an `inject`, a `cache`, a `state`, a `start`,
/// or a `stop` has its declarations, then `start`, then one block that
/// holds every `yield`, then `stop`, and nothing else; the block is
/// `{ ... }`, a `while`, or a `for` ... a source declares no `var`. A
/// source has no `when`."
fn source_body(
    declaration: &Declaration,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    let rejected = |diagnostics: &mut Diagnostics, at: Location, message: String| {
        diagnostics.emit(error(
            Category::Phase,
            codes::SOURCE_STATEMENT,
            at,
            message,
            "SOURCE-1",
        ));
    };
    let name = &declaration.name;
    let span = |site: OriginId| Location::new(file, body.origin(site).span);
    // SOURCE-1 forbids temporal inputs. A function parameter is fixed
    // at compile time (FN-17), so it supplies no input. The parameters
    // are its configuration's and then its own, as written (FN-18).
    for parameter in body
        .declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
    {
        // FN-5: `const` before the name.
        let names: Vec<&TokenSite> = body
            .origin(parameter.at)
            .tokens
            .iter()
            .map(|(_, token)| token)
            .take_while(|token| !token.is_colon())
            .filter(|token| token.is_identifier())
            .collect();
        let constant = names.len() > 1 && &*names[0].text == "const";
        let function = parameter
            .annotation
            .is_some_and(|ty| body.origin(own(body, ty).at).form == WrittenForm::FunctionType);
        if !constant && !function {
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::SOURCE_INPUT,
                    span(parameter.at),
                    format!("`{name}` is a source, and has no temporal parameter"),
                    "SOURCE-1",
                )
                .with_note("a source takes its configuration as `const` parameters"),
            );
        }
    }
    let constructs = own_constructs(body, roots(body));
    let statements = statements(body);
    let in_body = |site: OriginId| {
        statements
            .as_ref()
            .is_some_and(|statements| statements.iter().any(|statement| statement.at == site))
    };
    for construct in &constructs {
        let site = construct.site;
        let form = body.origin(site).form;
        match form {
            // "A source has no `when`", wherever it is written.
            WrittenForm::When => {
                if let Some((_, at)) = keyword(body, site, file) {
                    diagnostics.emit(error(
                        Category::Phase,
                        codes::SOURCE_WHEN,
                        at,
                        format!("`{name}` is a source, and a source has no `when`"),
                        "SOURCE-1",
                    ));
                }
            }
            // "A source declares no `var`."
            WrittenForm::LocalDecl
                if body
                    .origin(site)
                    .tokens
                    .first()
                    .is_some_and(|(_, word)| word.is_var()) =>
            {
                rejected(
                    diagnostics,
                    span(site),
                    format!(
                        "`{name}` is a source, and a source declares no `var`: what it keeps \
                         from one `yield` to the next is a `cache` or a `state`"
                    ),
                );
            }
            // It injects `clock`, `logger` and `global_state`, "and not
            // `out`, `scheduler`, or `alarm`".
            WrittenForm::InjectDecl => {
                let taken: Vec<String> = names(body, site)
                    .filter(|name| matches!(&*name.text, "out" | "scheduler" | "alarm"))
                    .map(|name| format!("`{}`", name.text))
                    .collect();
                if !taken.is_empty() {
                    rejected(
                        diagnostics,
                        span(site),
                        format!(
                            "`{name}` is a source, and does not inject {}: `yield` writes its \
                             output and sets its next evaluation",
                            taken.join(" or ")
                        ),
                    );
                }
            }
            _ => {}
        }
        // TIME-5 has the declarations and the lifecycle hooks at the
        // level of the body, in a source as in any node.
        if (is_declaration(form) || form == WrittenForm::LifecycleBlock)
            && !in_body(site)
            && let Some((word, at)) = keyword(body, site, file)
        {
            diagnostics.emit(error(
                Category::Phase,
                codes::NODE_NESTED,
                at,
                format!(
                    "`{}` stands in a node's body itself, and not inside another block",
                    word.text
                ),
                "TIME-5",
            ));
        }
    }
    let Some(statements) = statements else {
        return;
    };
    // "A source with no declaration and no hook has a body of
    // statements, `yield` among them."
    let structured = statements.iter().any(|statement| {
        let form = body.origin(statement.at).form;
        is_declaration(form) || form == WrittenForm::LifecycleBlock
    });
    if !structured {
        return;
    }
    // "Its declarations, then `start`, then one block that holds every
    // `yield`, then `stop`, and nothing else". Each statement has a
    // place in that order, and none comes before one it follows.
    #[derive(Clone, Copy, PartialEq, PartialOrd)]
    enum Place {
        Declarations,
        Start,
        Block,
        Stop,
    }
    let mut reached = Place::Declarations;
    // Where the block, `start` and `stop` were first written.
    let mut block: Option<Location> = None;
    let mut lifecycle: Vec<(&str, Location)> = Vec::new();
    for statement in &statements {
        let at = span(statement.at);
        let origin = body.origin(statement.at);
        let form = origin.form;
        // `{ ... }` as a statement is a block in an expression
        // statement.
        let is_block = match form {
            WrittenForm::While | WrittenForm::For => true,
            WrittenForm::Expr => origin
                .wrapped
                .is_some_and(|inner| body.origin(inner).form == WrittenForm::Block),
            _ => false,
        };
        let place = if is_declaration(form) {
            Place::Declarations
        } else if form == WrittenForm::LifecycleBlock {
            let Some((word, word_at)) = keyword(body, statement.at, file) else {
                continue;
            };
            // TIME-5: "At most one start and one stop are admitted."
            match lifecycle
                .iter()
                .find(|(earlier, _)| *earlier == &*word.text)
            {
                Some((_, first)) => {
                    diagnostics.emit(
                        error(
                            Category::Phase,
                            codes::NODE_DUPLICATE_HOOK,
                            word_at,
                            format!("a node has one `{}`, and this is a second", word.text),
                            "TIME-5",
                        )
                        .with_related(*first, "the first"),
                    );
                    continue;
                }
                None => lifecycle.push((&word.text, word_at)),
            }
            // "A `yield` in a hook" is no part of the one block.
            for inner in own_constructs(body, [*statement]).iter().filter(|inner| {
                inner.site != statement.at && body.origin(inner.site).form == WrittenForm::Yield
            }) {
                rejected(
                    diagnostics,
                    span(inner.site),
                    format!(
                        "a source yields in its one block, and this `yield` is in `{}`",
                        word.text
                    ),
                );
            }
            if word.is_start() {
                Place::Start
            } else {
                Place::Stop
            }
        } else if is_block {
            if let Some(first) = block {
                diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::SOURCE_STATEMENT,
                        at,
                        format!(
                            "`{name}` has one block that holds every `yield`, and this is a second"
                        ),
                        "SOURCE-1",
                    )
                    .with_related(first, "the first"),
                );
                continue;
            }
            block = Some(at);
            Place::Block
        } else if form == WrittenForm::When {
            // Reported above, as `source.when`.
            continue;
        } else {
            rejected(
                diagnostics,
                at,
                format!(
                    "`{name}` is a source with a declaration or a hook: its body is its \
                     declarations, `start`, one block that holds every `yield`, and `stop`"
                ),
            );
            continue;
        };
        if place < reached {
            if place == Place::Declarations {
                // TIME-5: "State/cache/inject declarations precede
                // executable hooks", and so the block they run around.
                if let Some((word, word_at)) = keyword(body, statement.at, file) {
                    diagnostics.emit(error(
                        Category::Phase,
                        codes::NODE_DECLARATION_ORDER,
                        word_at,
                        format!(
                            "`{}` follows a hook or the block: a source's declarations come \
                             first",
                            word.text
                        ),
                        "TIME-5",
                    ));
                }
            } else {
                rejected(
                    diagnostics,
                    at,
                    format!(
                        "`{name}` is out of order here: a source has its declarations, then \
                         `start`, then its one block, then `stop`"
                    ),
                );
            }
        } else {
            reached = place;
        }
    }
}

/// The body of a node: its declarations and then its hooks, and nothing
/// else (FN-2). `body` is the declaration's, with whether it is a
/// source.
fn node_body(
    declaration: &Declaration,
    (body, source): (&OwnerBody, bool),
    file: FileId,
    outputless: bool,
    diagnostics: &mut Diagnostics,
) {
    // A source is a node of another shape, with statements and `yield`
    // (SOURCE-1).
    if source {
        // SOURCE-1: "A source declares a result, which is what it exists
        // to publish: one with no result arrow rejects."
        if body.root(Slot::Result).is_none() {
            diagnostics.emit(error(
                Category::Phase,
                codes::SOURCE_RESULT,
                declaration.at,
                format!(
                    "`{}` is a source and must declare a result",
                    declaration.name
                ),
                "SOURCE-1",
            ));
        }
        source_body(declaration, body, file, diagnostics);
        return;
    }
    let statements = statements(body);
    // TIME-3: "A `when` nested in another block is rejected." TIME-5
    // has the declarations and the lifecycle hooks at the same level:
    // they "precede executable hooks", and "At most one start and one
    // stop are admitted."
    for construct in own_constructs(body, roots(body)) {
        let form = body.origin(construct.site).form;
        let in_body = statements.as_ref().is_some_and(|statements| {
            statements
                .iter()
                .any(|statement| statement.at == construct.site)
        });
        if !is_node_construct(form) || in_body {
            continue;
        }
        let Some((word, at)) = keyword(body, construct.site, file) else {
            continue;
        };
        diagnostics.emit(error(
            Category::Phase,
            codes::NODE_NESTED,
            at,
            format!(
                "`{}` stands in a node's body itself, and not inside another block",
                word.text
            ),
            if form == WrittenForm::When {
                "TIME-3"
            } else {
                "TIME-5"
            },
        ));
    }
    let Some(statements) = statements else {
        return;
    };
    // The first hook, once one is met: a declaration after it is out of
    // order.
    let mut hook: Option<Location> = None;
    // Where `start` and `stop` were first written.
    let mut lifecycle: Vec<(&str, Location)> = Vec::new();
    for statement in &statements {
        let form = body.origin(statement.at).form;
        if !is_node_construct(form) {
            // FN-2: "and nothing else: a local that every hook reads is
            // a `cache`, and work done once belongs in `start`."
            diagnostics.emit(
                error(
                    Category::Phase,
                    codes::NODE_STATEMENT,
                    Location::new(file, body.origin(statement.at).span),
                    format!(
                        "`{}` is a node, and its body holds only its declarations and its hooks",
                        declaration.name
                    ),
                    "FN-2",
                )
                .with_note(
                    "a local that every hook reads is a `cache`, and work done once belongs \
                     in `start`",
                ),
            );
            continue;
        }
        let Some((word, at)) = keyword(body, statement.at, file) else {
            continue;
        };
        if is_declaration(form) {
            // TIME-5: "State/cache/inject declarations precede
            // executable hooks."
            if let Some(hook) = hook {
                diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::NODE_DECLARATION_ORDER,
                        at,
                        format!(
                            "`{}` follows a hook: a node's declarations come before its hooks",
                            word.text
                        ),
                        "TIME-5",
                    )
                    .with_related(hook, "the first hook"),
                );
            }
            // TIME-7: `inject out` "is rejected for outputless
            // functions."
            if form == WrittenForm::InjectDecl && outputless {
                for name in names(body, statement.at).filter(|name| &*name.text == "out") {
                    diagnostics.emit(error(
                        Category::Injectable,
                        codes::INJECT_OUT_WITHOUT_RESULT,
                        Location::new(file, name.span),
                        format!(
                            "`out` is a node's result, and `{}` declares none",
                            declaration.name
                        ),
                        "TIME-7",
                    ));
                }
            }
        } else if is_hook(form) {
            hook.get_or_insert(at);
            if form == WrittenForm::LifecycleBlock {
                // TIME-5: "At most one start and one stop are admitted."
                match lifecycle
                    .iter()
                    .find(|(earlier, _)| *earlier == &*word.text)
                {
                    Some((_, first)) => diagnostics.emit(
                        error(
                            Category::Phase,
                            codes::NODE_DUPLICATE_HOOK,
                            at,
                            format!("a node has one `{}`, and this is a second", word.text),
                            "TIME-5",
                        )
                        .with_related(*first, "the first"),
                    ),
                    None => lifecycle.push((&word.text, at)),
                }
            }
        }
    }
}
