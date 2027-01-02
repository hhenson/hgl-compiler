//! Named refusals for graph lowering and target emission. A target
//! reports the reason and location as a local unsupported diagnostic, with the
//! issue that tracks the form ([`Reason::report`]).

use hgl_diagnostics::{Category, Code, Diagnostic, Location};

use crate::codes::local::COMPILER_FAULT;

/// Where this compiler's issues are.
const ISSUES: &str = "https://github.com/hhenson/hgl-compiler/issues";

/// A form the compiler cannot write, with its rule and task where known.
#[derive(Debug, PartialEq, Eq)]
pub struct Reason {
    /// Stable name used by the reason catalogue.
    pub name: &'static str,
    /// The form named in the diagnostic, as a noun phrase.
    pub text: &'static str,
    /// The governing language rule.
    pub rule: Option<&'static str>,
    /// The open compiler issue tracking the form.
    pub issue: Option<u32>,
    /// Why `issue` is `None`. Lowering's own reasons have the one or the
    /// other (`every_reason_names_its_issue_or_says_why_not`).
    pub untracked: Option<&'static str>,
}

impl Reason {
    /// The text of the refusal, with `detail` where the text has a place for it.
    pub fn form(&self, detail: Option<&str>) -> String {
        self.text.replacen("{}", detail.unwrap_or("unknown"), 1)
    }

    /// The report of this refusal at `at` by `target`, whose own code for a
    /// form it does not write is `unsupported`. `form` is the text with its
    /// details in place. A note gives the issue to follow, where there is one.
    /// [`RULED_OUT`] is no form to come, and is reported as a fault.
    pub fn report(
        &self,
        target: &str,
        unsupported: &'static str,
        at: Location,
        form: String,
    ) -> Diagnostic {
        let local =
            |code, message| Diagnostic::error(Category::Build, Code::Local(code), at, message);
        if self.name == RULED_OUT.name {
            return local(
                COMPILER_FAULT,
                format!("compiler fault: lowering met {form}"),
            )
            .with_note(format!("please report it, with the program, at {ISSUES}"));
        }
        let message = format!("the {target} target does not write {form} yet");
        let mut diagnostic = local(unsupported, message);
        diagnostic.unsupported_form = Some(form.into());
        diagnostic.unsupported_reason = Some(self.name);
        match self.issue {
            Some(issue) => diagnostic.with_note(format!("tracked by {ISSUES}/{issue}")),
            None => diagnostic,
        }
    }
}

/// Declares the catalogue of an emitter: a [`Reason`](crate::reasons::Reason) constant for each entry, with the
/// visibility given, and for the emitter's tests the list `$list` of them all. So a reason
/// and its place in the list cannot come apart.
///
/// An entry is `NAME = "text", rule, issue;`, or `NAME = "text", rule, None, "why";` where
/// it says why it has no issue ([`Reason::untracked`](crate::reasons::Reason::untracked)).
/// `#[macro_export]` puts the macro at the root
/// of this crate, and `$crate` names this crate wherever the macro is used.
#[macro_export]
macro_rules! refusal_catalogue {
    // The last part of an entry, which the arm below asks for.
    (@untracked) => { None };
    (@untracked $why:literal) => { Some($why) };
    ($shown:vis $list:ident: $(
        $name:ident = $text:literal, $rule:expr, $issue:expr $(, $why:literal)?;
    )*) => {
        $(
            #[doc = $text]
            $shown const $name: $crate::reasons::Reason = $crate::reasons::Reason {
                name: stringify!($name),
                text: $text,
                rule: $rule,
                issue: $issue,
                untracked: $crate::refusal_catalogue!(@untracked $($why)?),
            };
        )*

        #[cfg(test)]
        const $list: &[&$crate::reasons::Reason] = &[$(&$name),*];
    };
}

/// UNIT-12: A binding of a case of a `switch` over a connection, read after it.
pub const CASE_BINDING: Reason = Reason {
    name: "CASE_BINDING",
    text: "a binding of a case of a `switch` over a connection, read after it",
    rule: Some("UNIT-12"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5: A `return` in an `if` over a connection whose value is used here.
pub const VALUE_RETURN: Reason = Reason {
    name: "VALUE_RETURN",
    text: "a `return` in an `if` over a connection whose value is used here",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5, CTRL-15: a temporal return in a loop with no enumerable continuation.
pub const UNROLLED_RETURN: Reason = Reason {
    name: "UNROLLED_RETURN",
    text: "a `return` under a branch selected at runtime in a loop over ordinary values or a range with unresolved bounds",
    rule: Some("CTRL-14"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-13: A `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value.
pub const MISSING_VALUE: Reason = Reason {
    name: "MISSING_VALUE",
    text: "a `return` in an `if` over a connection that gives a `let` or a `var` its value, with a branch that has no value",
    rule: Some("CTRL-13"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-14: An assignment in a branch selected at runtime to this.
pub const ORDINARY_VAR: Reason = Reason {
    name: "ORDINARY_VAR",
    text: "an assignment in a branch selected at runtime to this",
    rule: Some("CTRL-14"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5: A branch that can reach its end with no `return`.
pub const OPEN_RETURN: Reason = Reason {
    name: "OPEN_RETURN",
    text: "a branch that can reach its end with no `return`",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-15: composition requires a resolved fixed-list size.
pub const LOOP_SIZE: Reason = Reason {
    name: "LOOP_SIZE",
    text: "a `for` over a connection of a list of this size",
    rule: Some("CTRL-15"),
    issue: Some(1041),
    untracked: None,
};

/// CTRL-5: expanding the remaining passes would exceed the target's budget.
pub const PASS_EXPANSION_LIMIT: Reason = Reason {
    name: "PASS_EXPANSION_LIMIT",
    text: "a graph exceeding the pass expansion limit for temporal loop returns",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5, CTRL-14: too many arms duplicate the remaining statements.
pub const CONTINUATION_LIMIT: Reason = Reason {
    name: "CONTINUATION_LIMIT",
    text: "a graph exceeding the continuation copy limit for guarded returns",
    rule: Some("CTRL-5"),
    issue: None,
    untracked: Some("a bound of the compiler, on the copies of what follows a guarded return"),
};

/// Refusals for graph composition loops and continuation expansion.
pub const EACH: &[&Reason] = &[&LOOP_SIZE, &PASS_EXPANSION_LIMIT, &CONTINUATION_LIMIT];

/// Refusals for selection in lowering.
pub const SELECTION: &[&Reason] = &[
    &CASE_BINDING,
    &VALUE_RETURN,
    &UNROLLED_RETURN,
    &MISSING_VALUE,
    &ORDINARY_VAR,
    &OPEN_RETURN,
];

/// GEN-2: a call of an instance that is not written.
pub const WIRE_INSTANCE: Reason = Reason {
    name: "WIRE_INSTANCE",
    text: "a call of an instance that is not written",
    rule: Some("GEN-2"),
    issue: None,
    untracked: Some("a bound of the compiler: a call past its limits on specialization (FN-17)"),
};

/// GEN-2: a lifted call of an instance that is not written.
pub const LIFT_INSTANCE: Reason = Reason {
    name: "LIFT_INSTANCE",
    text: "a lifted call of an instance that is not written",
    rule: Some("GEN-2"),
    issue: None,
    untracked: Some("no issue known: a native that takes a function has no instance (NATIVE-7)"),
};

/// ERR-7: a capture of a service's call (SVC-2).
pub const CAPTURE_SERVICE: Reason = Reason {
    name: "CAPTURE_SERVICE",
    text: "a `capture` of a call of a service",
    rule: Some("ERR-7"),
    issue: None,
    untracked: Some("no issue known"),
};

/// ERR-7, NATIVE-7: a capture of a native that has no wiring, whatever
/// provides it: #519 is of the choice among providers (NATIVE-4).
pub const CAPTURE_CALL: Reason = Reason {
    name: "CAPTURE_CALL",
    text: "a `capture` of a call of this",
    rule: Some("ERR-7"),
    issue: None,
    untracked: Some("no issue known: a native that a graph has no wiring for (NATIVE-7)"),
};

/// ERR-7: a `capture` of core's `map` or `reduce`, of a form with no wiring.
pub const CAPTURE_COLLECTION: Reason = Reason {
    name: "CAPTURE_COLLECTION",
    text: "a `capture` of this form of core's `map` or `reduce`",
    rule: Some("ERR-7"),
    issue: Some(370),
    untracked: None,
};

/// ERR-7: a `capture` of an instance that is not written.
pub const CAPTURE_INSTANCE: Reason = Reason {
    name: "CAPTURE_INSTANCE",
    text: "a `capture` of an instance that is not written",
    rule: Some("ERR-7"),
    issue: None,
    untracked: Some(
        "no issue known: a native that takes a function or a pack has no instance (NATIVE-7)",
    ),
};

/// EXPR-15: an assignment to this part of a connection.
pub const WIRE_PLACE: Reason = Reason {
    name: "WIRE_PLACE",
    text: "an assignment to this part of a connection",
    rule: Some("EXPR-15"),
    issue: None,
    untracked: Some("no issue known: an entry of an atomic, or a compound write at a live index"),
};

/// EXPR-7: a child of a connection.
pub const WIRE_CHILD: Reason = Reason {
    name: "WIRE_CHILD",
    text: "a child of a connection",
    rule: Some("EXPR-7"),
    issue: None,
    untracked: Some("no issue known: an entry of an atomic list at a live index"),
};

/// TYPE-5: a field left out, whose default the struct's type arguments give
/// no form.
pub const WIRE_FIELD_DEFAULT: Reason = Reason {
    name: "WIRE_FIELD_DEFAULT",
    text: "a default of a generic struct's field",
    rule: Some("TYPE-5"),
    issue: Some(2871),
    untracked: None,
};

/// MAP-2, FN-17: a keyed map that gives its child a function which the analyser
/// still defers. A child is given one that is settled (#2720).
pub const MAP_DEFERRED: Reason = Reason {
    name: "MAP_DEFERRED",
    text: "a keyed map giving its child a function that is not settled here",
    rule: Some("MAP-2"),
    issue: None,
    untracked: Some("no issue known, and no program known that reaches it"),
};

/// MAP-5: a keyed map with a nullable keys connection.
pub const MAP_KEYS: Reason = Reason {
    name: "MAP_KEYS",
    text: "a keyed map with a nullable keys connection",
    rule: Some("MAP-5"),
    issue: Some(370),
    untracked: None,
};

/// MAP-1, RED-4: core's `map` or `reduce` in a form with no wiring.
pub const COLLECTION_CALL: Reason = Reason {
    name: "COLLECTION_CALL",
    text: "this form of core's `{}`",
    rule: Some("NATIVE-7"),
    issue: Some(370),
    untracked: None,
};

/// FN-6, ERR-7: a call of a function written in place that the analyser accepts
/// and keeps no body of (`Callee::Unread`). One that reads a capture is such a
/// call, as a capture's name has no type of its own.
pub const UNREAD_CALL: Reason = Reason {
    name: "UNREAD_CALL",
    text: "a call of this function written in place",
    rule: Some("FN-6"),
    issue: None,
    untracked: Some("no issue known: its body reads a `capture` of the graph around it"),
};

/// NATIVE-7: this call of connections, of a native whose signature or arguments
/// a graph has no wiring for. Lowering does not ask whether one is provided,
/// which the target does: #519 is of the choice among providers (NATIVE-4).
pub const WIRE_NATIVE: Reason = Reason {
    name: "WIRE_NATIVE",
    text: "this call of connections",
    rule: Some("NATIVE-7"),
    issue: None,
    untracked: Some("no issue known: a native that a graph has no wiring for"),
};

/// FN-3: this connection.
pub const WIRE_CONNECTION: Reason = Reason {
    name: "WIRE_CONNECTION",
    text: "this connection",
    rule: Some("FN-3"),
    issue: None,
    untracked: Some("no issue known: a delta made of connections"),
};

/// TYPE-8: a nullable connection boxed whole into an `any`.
pub const WIRE_WIDEN: Reason = Reason {
    name: "WIRE_WIDEN",
    text: "a nullable connection taken whole as an `any`",
    rule: Some("TYPE-8"),
    issue: None,
    untracked: Some("no issue known: `any` itself is no temporal value on the target yet"),
};

/// CTRL-5: a wiring-time `if` whose value is a connection returns.
pub const CHOICE_RETURN: Reason = Reason {
    name: "CHOICE_RETURN",
    text: "a `return` in an `if` whose value is used here",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5, CTRL-10: a block used without its enclosing continuation.
pub const BLOCK_RETURN: Reason = Reason {
    name: "BLOCK_RETURN",
    text: "a `return` in a connection block used inside another expression",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// CTRL-5, EXPR-17: the enclosing graph owns the return, not the pass.
pub const COMPREHENSION_RETURN: Reason = Reason {
    name: "COMPREHENSION_RETURN",
    text: "a `return` from the enclosing graph in a list comprehension",
    rule: Some("CTRL-5"),
    issue: Some(1042),
    untracked: None,
};

/// EXPR-6, CTRL-14: selecting the operand would also select a write.
pub const GUARDED_ASSIGNMENT: Reason = Reason {
    name: "GUARDED_ASSIGNMENT",
    text: "an assignment in a Boolean operand that reads a guarded nullable payload",
    rule: Some("EXPR-6"),
    issue: Some(1042),
    untracked: None,
};

/// FN-3: a statement of a graph that is a connection nothing takes.
pub const CONNECTION_HERE: Reason = Reason {
    name: "CONNECTION_HERE",
    text: "a connection here",
    rule: Some("FN-3"),
    issue: None,
    untracked: Some("no issue known: a dropped connection is a warning by ERR-10"),
};

/// What a check before lowering rejects. A site gives the rule: see
/// `wire::Unwritten::ruled_out`.
pub const RULED_OUT: Reason = Reason {
    name: "RULED_OUT",
    text: "a form that {} rules out, which a check should have reported",
    rule: None,
    issue: None,
    untracked: Some("no form of the language: a checked program does not reach it"),
};

/// CEVAL-1: a program whose core has no `replay` or `record`.
pub const EVAL_CORE: Reason = Reason {
    name: "EVAL_CORE",
    text: "an eval with no core `{}`",
    rule: Some("CEVAL-1"),
    issue: None,
    untracked: Some("no form of the language: the program is given without the whole of core"),
};

/// Refusals for the plan of a run in lowering (`runs`).
pub const RUNS: &[&Reason] = &[&EVAL_CORE];

/// Refusals for wiring a graph in lowering.
pub const WIRE: &[&Reason] = &[
    &LIFT_INSTANCE,
    &CAPTURE_COLLECTION,
    &CAPTURE_CALL,
    &CAPTURE_SERVICE,
    &CAPTURE_INSTANCE,
    &WIRE_PLACE,
    &WIRE_CHILD,
    &WIRE_FIELD_DEFAULT,
    &MAP_DEFERRED,
    &MAP_KEYS,
    &WIRE_CONNECTION,
    &WIRE_WIDEN,
    &CHOICE_RETURN,
    &BLOCK_RETURN,
    &COMPREHENSION_RETURN,
    &GUARDED_ASSIGNMENT,
    &WIRE_NATIVE,
    &COLLECTION_CALL,
    &UNREAD_CALL,
    &WIRE_INSTANCE,
    &CONNECTION_HERE,
    &RULED_OUT,
];
