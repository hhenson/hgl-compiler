//! The `bind` of an application or a test (SVC-11): the adaptor it names,
//! the options it gives it, the path, and the bounds of `bind` itself
//! (SVC-20, SVC-44). Part of the typing pass ([`super`]). Where a `bind`
//! stands is the declaration walk's (`declare`), and what two of them
//! serve is admission's (hgl-compiler#1997).

use crate::near_names::among_names;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};
use std::cell::OnceCell;
use std::collections::HashSet;

use super::Typer;
use super::operands::SourceUse;
use super::slots::must_be_given;
use crate::body::terms::Operand;
use crate::body::{Slot, TokenSite};
use crate::constant::Fault;
use crate::declared::placed;
use crate::hir::{Argument, Bind, Body, Expr, ExprKind, Stmt, ValueCategory};
use crate::program::{DeclarationKind, INTERFACE_PATH};
use crate::services::signature_of;
use crate::types::{
    Argument as GenericArgument, CallArguments, ConstantValue, Parameter, Scalar, Signature, Type,
};
use crate::{codes, error, local_error};

/// An adaptor: its module and its declaration there.
type Id = (usize, usize);

/// The options of `bind` itself, each a bound on a queue of a native
/// adaptor, with the rule that gives it.
const BOUNDS: [(&str, &str); 2] = [("max_pending", "SVC-20"), ("max_status_pending", "SVC-44")];

impl Typer<'_> {
    /// Reads one `bind`. Each value in it is value code, "evaluated once
    /// before the run's graph is built, and read as a constant's is"
    /// (SVC-11 item 4). `None` where no adaptor is named, which is
    /// reported.
    /// SVC-3b item 5: `applied` supplies the generic arguments an open
    /// binding leaves out. They meet the same checks as written ones.
    pub(super) fn bind_statement_for(
        mut self,
        applied: Option<&[GenericArgument]>,
        store: Option<&Body>,
    ) -> Option<Body> {
        self.modes.enter_value_code();
        if self.env.declaration.test_owner.is_none() {
            self.inherit_configuration(store);
        }
        let node = self
            .env
            .declaration
            .source_root(self.env.program, Slot::Body)?;
        // The parser has reported a `bind` with no name.
        let target = node.operand(Operand::Target)?;
        let adaptor = self.bound_adaptor(&target);
        let bounds = self.bounds(&node, adaptor);
        let path = node.operand(Operand::Value).map(|path| self.path(&path));
        let Some((name, adaptor)) = target.name().zip(adaptor) else {
            // What it is given is read for what it reports itself.
            for (_, value) in target.configuration().collect::<Vec<_>>() {
                self.expression(&value, Some(&Type::Unknown));
            }
            return None;
        };
        let signature = signature_of(self.env.program, adaptor)?;
        let applied = applied.map(|arguments| CallArguments {
            at: target.at(),
            arguments: arguments
                .iter()
                .map(|argument| (target.at(), argument.clone()))
                .collect(),
            declined: Vec::new(),
        });
        let written = self.env.call_of(target.owner, target.used);
        let written = written.or(applied.as_ref());
        let generic = written.is_none() && !signature.generics.is_empty();
        let (kind, ty) = if generic {
            (self.open_options(&name, &target, signature), Type::Unknown)
        } else {
            let reported = self.results.diagnostics.len();
            // SVC-11, GEN-10b: the direct adaptor call owns the same
            // allowance across retries as an ordinary named call.
            let read = self.with_witness_limit(target.at(), |typer| {
                typer.call_function(&name, &target, adaptor, None, written)
            })?;
            // FN-3: no option is a connection.
            self.constants_of(&read.0);
            // ERR-9: one report for one `bind`.
            if self.results.diagnostics.len() == reported {
                self.bound_instances(target.at(), adaptor, &read.0);
            }
            read
        };
        let [max_pending, max_status_pending] = bounds;
        let bind = Bind {
            adaptor,
            call: Expr {
                kind,
                ty,
                at: target.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            },
            generic,
            path,
            max_pending,
            max_status_pending,
            at: node.at(),
        };
        Some(Body {
            locals: self.flow.take_locals(),
            statements: vec![Stmt::Bind(Box::new(bind))],
        })
    }

    /// Tests each instance a `bind` at `at` gives the interfaces of a
    /// generic adaptor (SVC-3b item 8, SVC-41, SVC-42 item 5): what
    /// `serves` writes, with the generic arguments of `call` in place.
    /// One given a type pack is left to admission (#1997).
    fn bound_instances(&mut self, at: Location, adaptor: Id, call: &ExprKind) {
        let program = self.env.program;
        let ExprKind::Call { callee, .. } = call else {
            return;
        };
        let Some(signature) = signature_of(program, adaptor) else {
            return;
        };
        if callee.generics().is_empty() || !callee.type_packs().is_empty() {
            return;
        }
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(callee.generics())
            .collect();
        let mut served = program.modules[adaptor.0].served[adaptor.1].clone();
        for (_, argument) in served.iter_mut().flat_map(|each| &mut each.arguments) {
            *argument = placed(argument, &map);
        }
        self.check_instances(&served, Some(at));
    }

    /// The adaptor `target` names (SVC-11 item 9): "one that nothing
    /// binds rejects (`name.unknown`), and one that is no adaptor, an
    /// interface's among them, rejects".
    fn bound_adaptor(&mut self, target: &SourceUse) -> Option<Id> {
        let program = self.env.program;
        let name = target.name()?;
        let at = Location::new(self.env.file, name.span);
        // A name nothing binds has been reported where it was looked up.
        let (module, declarations) = self.named_declarations(target)?;
        let kind_of = |index: usize| program.modules[module].declarations[index].kind;
        if let Some(&adaptor) = declarations
            .iter()
            .find(|&&index| kind_of(index).is_adaptor())
        {
            return Some((module, adaptor));
        }
        let what = declarations
            .first()
            .map_or(String::new(), |&index| kind_of(index).describe());
        let mut report = local_error(
            Category::Type,
            codes::local::BIND_ADAPTOR,
            at,
            format!(
                "`{}` is no adaptor but a {what}, and is not bound",
                name.text
            ),
            "SVC-11",
        );
        if let Some(&index) = declarations.first() {
            let declared = program.modules[module].declarations[index].at;
            report = report.with_related(declared, "declared here");
        }
        self.results.diagnostics.emit(report);
        None
    }

    /// The options of `bind` itself, in the order of [`BOUNDS`]. "`bind`
    /// has no other option" (SVC-20 item 5).
    fn bounds(&mut self, node: &SourceUse, adaptor: Option<Id>) -> [Option<Expr>; 2] {
        let mut read: [Option<(Expr, Location)>; 2] = [None, None];
        for (option, value) in node.configuration().collect::<Vec<_>>() {
            let at = Location::new(self.env.file, option.span);
            let word = option.text.as_ref();
            let place = BOUNDS.iter().position(|(name, _)| *name == word);
            if place.is_none() {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`bind` has no option `{word}`"),
                        "SVC-20",
                    )
                    .with_note("an adaptor's own options follow its name")
                    .seeking(
                        word,
                        among_names("`bind`", "an option", BOUNDS.iter().map(|(name, _)| *name)),
                    ),
                );
            }
            let first = place.and_then(|place| read[place].as_ref().map(|(_, first)| *first));
            if let Some(first) = first {
                self.given_twice(word, at, first);
            }
            let Some(place) = place.filter(|_| first.is_none()) else {
                self.expression(&value, Some(&Type::Unknown));
                continue;
            };
            let limit = self.bound(BOUNDS[place], &value);
            read[place] = Some((limit, at));
            // SVC-20 item 2, SVC-44.
            if let Some((module, index)) = adaptor
                && let declaration = &self.env.program.modules[module].declarations[index]
                && declaration.kind != DeclarationKind::NativeAdaptor
            {
                self.results.diagnostics.emit(
                    local_error(
                        Category::Type,
                        codes::local::BIND_BOUND,
                        at,
                        format!(
                            "`{}` is no native adaptor, and has no queue for `{word}` to bound",
                            declaration.name
                        ),
                        BOUNDS[place].1,
                    )
                    .with_related(declaration.at, "adaptor declared here"),
                );
            }
        }
        read.map(|read| read.map(|(limit, _)| limit))
    }

    /// Reports the option `word`, given again at `at`.
    fn given_twice(&mut self, word: &str, at: Location, first: Location) {
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::ARGUMENT_DUPLICATE,
                at,
                format!("the option `{word}` is given twice"),
                "EXPR-2",
            )
            .with_related(first, "first given here"),
        );
    }

    /// The bound `name` written at `node`, "an `i64` more than zero". One
    /// that only running its value code shows is not judged here.
    fn bound(&mut self, (name, rule): (&str, &'static str), node: &SourceUse) -> Expr {
        let count = Type::Scalar(Scalar::I64);
        let value = self.expression(node, Some(&count));
        let value = self.fit(value, &count, &format!("the option `{name}`"));
        if let Ok(ConstantValue::Int(limit)) = self.source_constant(node, Some(&count))
            && limit <= 0
        {
            self.results.diagnostics.emit(local_error(
                Category::Type,
                codes::local::BIND_BOUND,
                node.at(),
                format!("`{name}` is more than zero"),
                rule,
            ));
        }
        value
    }

    /// The path after `at`: a compile-time `str`, as a call's `path` is
    /// (SVC-3 item 2).
    fn path(&mut self, node: &SourceUse) -> Expr {
        let text = Type::Scalar(Scalar::Str);
        let reported = self.results.diagnostics.len();
        let value = self.expression(node, Some(&text));
        let value = self.fit(value, &text, &format!("the `{INTERFACE_PATH}` of a `bind`"));
        if self.results.diagnostics.len() == reported
            && matches!(
                self.source_constant(node, Some(&text)),
                Err(Fault::NotConstant)
            )
        {
            self.path_not_constant(node);
        }
        value
    }

    /// Reads the options of a generic adaptor bound with no generic
    /// arguments (SVC-3b item 4). It has an instantiation for each set of
    /// arguments in use, which the graph of a run gives, so an option
    /// whose type names a generic parameter is held to it there
    /// (hgl-compiler#1997) and its value is read alone here.
    fn open_options(
        &mut self,
        name: &TokenSite,
        target: &SourceUse,
        signature: &Signature,
    ) -> ExprKind {
        let mut given: Vec<(usize, Location)> = Vec::new();
        let mut arguments = Vec::new();
        // The options not given, listed once for the reports of this target.
        let options = OnceCell::new();
        let options_of = || {
            let written: HashSet<String> = target
                .configuration()
                .map(|(option, _)| option.text.to_string())
                .collect();
            let names = signature.parameters.iter().map(|parameter| &parameter.name);
            let names = names.filter(|name| !written.contains(*name));
            among_names(format!("`{}`", name.text), "an option", names)
        };
        for (option, value) in target.configuration().collect::<Vec<_>>() {
            let at = Location::new(self.env.file, option.span);
            let word = option.text.as_ref();
            let place = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == word);
            let first = place.and_then(|place| {
                given
                    .iter()
                    .find(|(earlier, _)| *earlier == place)
                    .map(|(_, first)| *first)
            });
            if place.is_none() {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`{}` has no option `{word}`", name.text),
                        "SVC-11",
                    )
                    .seeking(word, options.get_or_init(options_of).clone()),
                );
            }
            if let Some(first) = first {
                self.given_twice(word, at, first);
            }
            let Some(place) = place.filter(|_| first.is_none()) else {
                self.expression(&value, Some(&Type::Unknown));
                continue;
            };
            given.push((place, at));
            let ty = &signature.parameters[place].ty;
            let settled = !ty.any_part(
                &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
                &|constant| constant.value.key().is_none(),
            );
            let read = if settled {
                let read = self.expression(&value, Some(ty));
                self.fit(read, ty, &format!("the option `{word}`"))
            } else {
                self.expression(&value, None)
            };
            arguments.push(Argument {
                parameter: Some(place),
                pack: None,
                value: read,
            });
        }
        // SVC-11 item 4 uses function configuration rules: a nullable
        // option has an implicit null default (UNIT-8).
        let missing = signature
            .parameters
            .iter()
            .enumerate()
            .filter(|(place, parameter)| {
                must_be_given(parameter) && !given.iter().any(|(given, _)| given == place)
            });
        for (_, Parameter { name: option, .. }) in missing {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, name.span),
                format!("`{}` is bound without its option `{option}`", name.text),
                "SVC-11",
            ));
        }
        super::calls::unread_call_kind(arguments)
    }
}
