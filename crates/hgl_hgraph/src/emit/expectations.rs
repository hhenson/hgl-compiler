//! Writes a declaration's `expect` lines as guards as the program runs
//! (FN-20). Part of the transpiler, the last stage.
//!
//! FN-20: "As the program runs the lines are guards, checked in the
//! order written: the first whose condition is false raises an `error`
//! of its code, whose message is `expect` and the condition as written
//! ... and the lines after it are not evaluated." Each line is written
//! as a block of its own, in the order written, where the place checks
//! it:
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A line of a value function | at the top of its body, before its statements: `if (!(places >= 0)) { ::hglrt::fail("numeric.out_of_range", "expect places >= 0"); }`, an execution failure of the call (ERR-1) |
//! | A line of a value function that gives `result<U, error>` | the same, with `return ::std::unexpected(::hglrt::make_error("expect ...", ::std::string{"..."}));`: the function's own `err(...)` (ERR-5) |
//! | A line of a value function lifted in a graph (FN-6) | its function's: the node calls the function each time it is evaluated |
//! | A line of a graph | at the top of its `compose`, a failure of the graph's building; a graph with a line is fallible composition, so in a temporal branch it is built where the branch is selected (CTRL-2, `hgl_lower::graphs`) |
//! | A line of a node that reads no input | in its `start`, before the hook's own statements, a failure of the node's start; the node is given a `start` for it |
//! | A line of a node that reads an input | in its `eval`, before its first `when`, under the validity of each input it reads, one with children where no struct, tuple, fixed list or window in it is valid and not all valid, `::hglrt::fn_admitted` (FN-12, core's LIFT-11), then each input it reads read whole, `const auto expected_00_ = ...;`, and the condition reading that value under the input's name a block in: a failure of the node |
//! | A line of a source | in its `start`, after its state and caches are initialised (TIME-5) and before the hook's own statements, as a node's that reads no input: a source has no input (SOURCE-1) |
//!
//! A node's line that reads an input is no handler: it subscribes to no
//! input. It counts in the node's validity by the inputs it reads
//! (TIME-4, `hgl_lower::nodes::Input::required`), so an input that only a
//! handler requires is tested by the handler, and the line is checked
//! at every evaluation where its own inputs are valid.
//!
//! Each line's code is given the HGL file and line of the `expect` with
//! `#line`, so a failure names the line that raised it.
//!
//! An instance of a generic declaration (GEN-2), and one written by
//! instance for its function or pack parameters (FN-17, FN-8), writes
//! its declaration's lines with its arguments in place, as the analyser
//! placed them with its body (`hgl_lower::instances::Instance`). Not
//! written, and reported: a line that does not read in the instance, a
//! call in it selecting no candidate there (GEN-7), which the analyser
//! reports at the call that makes the instance.

use hgl_analyser::Type;
use hgl_analyser::hir::{Body, Expectation, Expectations, Stmt};
use hgl_lower::instances::Instance;

use super::Emitter;
use super::names::{self, LocalNames};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// What a false line does, as ERR-5 says for the place (FN-20).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Raising {
    /// An execution failure (ERR-1) of what checks it: the call of a
    /// value function, a node's evaluation or start, a graph's building.
    Fails,
    /// The value function's own failure, an `err(...)` it returns: one
    /// that gives `result<U, error>`.
    Returns,
}

impl Raising {
    /// How a value function of `result` raises: [`Raising::Returns`] for
    /// one that gives `result<U, error>`.
    pub(super) fn of(result: Option<&Type>) -> Raising {
        match result {
            Some(Type::Result { error, .. }) if **error == Type::Error => Raising::Returns,
            _ => Raising::Fails,
        }
    }
}

/// One line to write, with the C++ of what must hold before it is
/// checked: the validity of each input a node's line reads. Empty where
/// it is checked wherever it is reached.
pub(super) struct Guard<'g> {
    /// The line.
    pub(super) line: &'g Expectation,
    /// What must hold for the line to be checked; the line is passed
    /// over where one does not.
    pub(super) admitted: Vec<String>,
    /// Each input the line reads, a local, with the C++ that reads its
    /// value whole once the line is admitted: the condition reads that
    /// value, as a lifted function's argument is read (FN-12).
    pub(super) bound: Vec<(usize, String)>,
}

impl<'g> Guard<'g> {
    /// A line checked wherever it is reached.
    pub(super) fn always(line: &'g Expectation) -> Self {
        Guard {
            line,
            admitted: Vec::new(),
            bound: Vec::new(),
        }
    }
}

impl<'a> Emitter<'a> {
    /// ERR-17.3-4. A user function reports its own operations. Its caller
    /// remains available to a false expect.
    pub(super) fn enter_body(&self) -> String {
        if self.position.is_none() {
            return String::new();
        }
        let site = if self.program.core() == Some(self.module) {
            "::hglrt::CallSite::current"
        } else {
            "::std::source_location{}"
        };
        format!("{INDENT}const ::hglrt::CallSite body_site_{{{site}}};\n")
    }

    /// FN-20, GEN-2: the `expect` lines of declaration `index` of the
    /// module, or of its instance whose suffix is `instance`
    /// ([`Instance::suffix`]), with the instance's arguments in place.
    /// `None` where it has none, or where the instance's could not be
    /// placed ([`Emitter::declines_instance_expectations`]).
    pub(super) fn expectations_of(
        &self,
        index: usize,
        instance: Option<&str>,
    ) -> Option<&'a Expectations> {
        let lines = match instance {
            None => self.program.modules[self.module].expectations.get(index),
            Some(suffix) => self
                .instances
                .declared(self.module, index)
                .iter()
                .find(|instance| instance.suffix == suffix)
                .and_then(|instance| instance.expectations.as_ref()),
        };
        lines.filter(|lines| !lines.lines.is_empty())
    }

    /// FN-20, GEN-2: the target writes no guard for an `expect` line of
    /// `instance`, an instance of declaration `index`, that does not read
    /// in the instance (`Instance::expectations` is `None` though the
    /// declaration has lines). It declines one, so no line is left
    /// unchecked: the instance's piece is broken, and so is each that
    /// reaches it. True when it declined.
    pub(super) fn declines_instance_expectations(
        &mut self,
        index: usize,
        instance: &Instance,
    ) -> bool {
        let Some(line) = self.program.modules[self.module]
            .expectations
            .get(index)
            .and_then(|expectations| expectations.lines.first())
            .filter(|_| instance.expectations.is_none())
        else {
            return false;
        };
        self.refuse(line.at, &reasons::EXPECT_INSTANCE);
        true
    }

    /// Writes into `text`, `depth` levels in, the guard of each of
    /// `guards`, lines of `expectations`, in the order given, each
    /// raising as `raising` says. `names` names the conditions' locals
    /// (`LocalNames::with_parameters`). The caller holds the context the
    /// conditions are read in: none for value code, a hook's for a node.
    pub(super) fn guards(
        &mut self,
        expectations: &Expectations,
        guards: &[Guard<'_>],
        names: &LocalNames,
        raising: Raising,
        depth: usize,
        text: &mut String,
    ) {
        let library = runtime::NAMESPACE;
        // The copy rule (`hgl_lower::copies`, EXPR-3) reads the
        // conditions, a block's `let`s and `var`s among them, as a body's
        // statements.
        let body = Body {
            locals: expectations.locals.clone(),
            statements: guards
                .iter()
                .map(|guard| Stmt::Expr(guard.line.condition.clone()))
                .collect(),
        };
        let mut scope = Scope::with_names(self.program, &body, names.clone());
        let indent = INDENT.repeat(depth);
        for guard in guards {
            let line = guard.line;
            // FN-20: "whose message is `expect` and the condition as
            // written".
            let message = names::string(&format!("expect {}", line.written));
            let code = names::string(&line.code);
            let raise = match raising {
                Raising::Fails if self.position.is_some() => {
                    let site = self.source_location(line.at);
                    let caller = if matches!(self.kind(), Some(super::nodes::Kind::Hook(_))) {
                        "caller_.value().where"
                    } else {
                        "body_site_.previous"
                    };
                    format!("::{library}::failed_expect({code}, {message}, {caller}, {site});")
                }
                Raising::Fails => format!("::{library}::fail({code}, {message});"),
                Raising::Returns => format!(
                    "return ::std::unexpected(::{library}::make_error({message}, ::std::string{{{code}}}));"
                ),
            };
            let mut inner = depth + 1;
            let mut checked = String::new();
            // FN-12: each input the line reads is read whole once, and the
            // condition reads that value under the input's own name, a
            // block in: C++ lets an inner block's name hide a parameter's.
            if !guard.bound.is_empty() {
                let outer = INDENT.repeat(inner);
                let mut hidden = String::new();
                for (local, read) in &guard.bound {
                    let held = names::temporary("expected", self.temporary());
                    let name = scope.local(*local);
                    checked.push_str(&format!("{outer}const auto {held} = {read};\n"));
                    hidden.push_str(&format!("{outer}{INDENT}const auto& {name} = {held};\n"));
                }
                checked.push_str(&format!("{outer}{{\n{hidden}"));
                inner += 1;
            }
            let within = INDENT.repeat(inner);
            self.with_statement_prelude(&mut scope, inner, &mut checked, |emitter, scope, out| {
                let condition = emitter.expression(scope, &line.condition);
                out.push_str(&format!(
                    "{within}if (!({condition}))\n{within}{{\n{within}{INDENT}{raise}\n{within}}}\n"
                ));
            });
            if !guard.bound.is_empty() {
                checked.push_str(&format!("{}}}\n", INDENT.repeat(depth + 1)));
            }
            let opening = if guard.admitted.is_empty() {
                format!("{indent}{{\n")
            } else {
                format!("{indent}if ({})\n{indent}{{\n", guard.admitted.join(" && "))
            };
            let number = self.line_of(line.at);
            let block = format!("{opening}{checked}{indent}}}\n");
            text.push_str(&format!("{indent}// expect, line {number} (FN-20)\n"));
            // The HGL file and line of the `expect`, which a failure of it
            // names (`stamped`).
            match self.line_directive(line.at) {
                Some(directive) => text.push_str(&super::stamped(&directive, &block)),
                None => text.push_str(&block),
            }
        }
    }
}
