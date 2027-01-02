//! Named refusals of the hgraph C++ emitter: the forms it does not write yet.
//!
//! Each refusal, by one of them or by one of lowering's, is reported through
//! [`Refusal::report`]. It takes no free text, so each report carries a name
//! with its text, and the issue that tracks the form where there is one.
//!
//! `Emitter::refuse` and `Emitter::missing_reason` report one in the piece being
//! written. A site that gives its report elsewhere calls [`Refusal::report`]
//! itself: the replay of a piece's boxes (`equality`), the declaration of a native
//! type, which is reported only where it is reached (`natives`), and the
//! providers, which are written apart from any piece (`provider`).

use std::fmt::{self, Display};

use hgl_diagnostics::{Diagnostic, Location};
use hgl_lower::reasons::Reason;

use crate::codes;

hgl_lower::refusal_catalogue! {
    pub(super) CATALOGUE:
    RESULT_VALUE = "a call's result connection taken as its T", Some("ERR-15"), None;
    RESULT_NULLABLE = "a result connection taken as its `T?`", Some("ERR-15"), None;
    NULLABLE_COMPARISON = "this connection", Some("OPS-2"), None;
    READ_OUTSIDE = "a connection read outside a graph", Some("ERR-12"), None;
    WHOLE_WINDOW = "a window given whole in a `{}` (give what changed instead, with `delta_value`)", Some("TIME-7"), Some(2417);
    MAP_OUTSIDE = "a keyed map outside temporal composition", Some("MAP-1"), None;
    REDUCTION_OUTSIDE = "an ordered reduction outside temporal composition", Some("RED-5"), None;
    ADAPTOR_INSTANCE = "an adaptor with these generic arguments", Some("GEN-2"), None;
    UNWIRED_CALL = "this call of connections", Some("NATIVE-7"), None;
    DISPATCH_UNUSED = "a dispatch outside a running program", Some("GEN-39"), None;
    MESH_ASK = "a mesh ask", Some("MESH-1"), None;
    CONNECTION_HERE = "a connection here", Some("FN-3"), None;
    FIELD_PORT = "a field of a connection", Some("EXPR-7"), None;
    CHILD_CAPABILITY = "a `{}` read as configuration of a selected branch", Some("CAP-1"), Some(1042);
    VALUE_FUNCTION_BODY = "a value function with no body", Some("FN-1"), None;
    EXPECT_INSTANCE = "an `expect` line that does not read in its instance of a generic declaration", Some("FN-20"), None;
    WHOLE_PACK_READ = "a read of a pack as a whole", Some("GEN-10"), None;
    CONSTANT_VALUE = "a constant with no value", Some("UNIT-13"), None;
    CONSTANT_FAILURE = "a constant whose value propagates a failure", Some("UNIT-13"), None;
    VALUE_TYPE = "the type `{}`", Some("TYPE-1"), None;
    ANY_CONVERSION = "a conversion from `{}` to `{}`", Some("TYPE-8"), None;
    COMPARED_BOXES = "a comparison of boxes in a compile-time argument with declared equality for `{}`", Some("TYPE-8"), None;
    BOXED_EQUALITY = "boxing `{}` into `any` with declared equality for `{}`", Some("TYPE-8"), None;
    ENUM_DECLARATION = "an enum", Some("TYPE-7"), None;
    ENUM_MEMBER_NUMBERS = "an enum with unresolved member numbers", Some("TYPE-7"), None;
    NATIVE_TYPE = "the native type `{}`{}", Some("NATIVE-7"), Some(519);
    TEMPORAL_SCHEMA = "a temporal value of `{}`", Some("TYPE-9"), None;
    TEMPORAL_READ = "a read of a temporal value of `{}`", Some("TIME-1"), None;
    TEMPORAL_PUBLICATION = "a publication of `{}`", Some("TIME-7"), None;
    TEMPORAL_DELTA = "the delta of `{}`", Some("END-3"), None;
    CONSTANT_CONNECTION = "a constant connection of `{}`", Some("FN-3"), None;
    TRACE_CELL = "a trace of `{}`", Some("TST-5"), None;
    ENUM_MEMBER = "this member", Some("TYPE-7"), None;
    VALUE_EXPRESSION = "this expression", None, None;
    TUPLE_POSITION = "a tuple's position that is no literal", Some("EXPR-7"), None;
    ELEMENT_READ = "this read of an element", Some("EXPR-7"), None;
    EMPTY_VALUE_BLOCK = "a block with no value", Some("EXPR-5"), None;
    ERROR_PART = "this part of an error", None, None;
    PLAIN_ABSTRACT = "this use of a connection that has a plain abstract struct in it", Some("TIME-9a"), None;
    STRUCT_TEST = "a test of the struct that a value holds", Some("EXPR-34"), None;
    TRACE_COMPARISON = "a comparison of traces", Some("TST-4"), None;
    TRACE_VALUE = "a trace", None, None;
    VALUE_BLOCK_STATEMENTS = "a block or an `if` with statements, as a value", Some("EXPR-5"), None;
    VALUE_BLOCK_RETURN = "a block or an `if` that returns, as a value", Some("CTRL-13"), None;
    UNRESOLVED_TYPE_VALUE = "a type value that is not resolved", Some("TYPE-18"), None;
    TEMPORAL_LITERAL = "a literal of `{}`", Some("TYPE-2"), None;
    VALUE_LITERAL = "this literal", Some("TYPE-1"), None;
    VALUE_ASSIGNMENT = "an assignment to this place", Some("EXPR-3"), None;
    LOOP_CONDITION_FAILURE = "a `?` in a loop's condition", Some("CTRL-12"), None;
    VALUE_FOR = "a `for` loop over this", Some("CTRL-12"), None;
    VALUE_ASSERT = "`assert` here", Some("TST-7"), None;
    VALUE_ASSERT_RAISES = "this `assert raises`", Some("TST-8"), None;
    WHILE_CONDITION = "a `while` with no condition", Some("CTRL-12"), None;
    VALUE_YIELD = "a `yield`", None, None;
    VALUE_HOOK = "a hook", None, None;
    VALUE_INJECT = "an injected capability", Some("CAP-1"), None;
    VALUE_STATEMENT = "this statement", None, None;
    TEMPORAL_CALL_IN_VALUE_CODE = "a call of a temporal function", Some("FN-1"), None;
    ANONYMOUS_CALL_CAPTURE = "an anonymous function with no enclosing capture", Some("FN-17"), None;
    REQUIRED_CALL = "an operation a generic declaration requires", Some("GEN-7"), None;
    UNRESOLVED_FUNCTION_ARGUMENT = "an unresolved function argument", Some("FN-17"), None;
    VALUE_CALL = "this call", None, None;
    VALUE_CALL_INSTANCE = "a call of an instance that is not written", Some("GEN-2"), None;
    PART_EQUALITY = "a part compared by `{}`, which takes options", Some("OPS-2"), None;
    UNSELECTED_PART_EQUALITY = "a part of `{}`, whose `==` selects no one candidate", Some("OPS-2"), None;
    RECURSIVE_EQUALITY = "`==` of `{}`, which holds itself, by a part's own `==`", Some("OPS-2"), None;
    NATIVE_FUNCTION = "the native function `{}`{}", Some("NATIVE-7"), Some(519);
    UNDESCRIBED_TYPE = "the native function `{}` for this type ({} has no description for a native function)", Some("NATIVE-7"), None;
    VALUE_PACK_ARGUMENT = "an argument given to a pack", Some("GEN-10"), None;
    VALUE_CALL_ENDPOINT_CAPTURE = "this captured endpoint", Some("FN-14"), None;
    VAR_ARGUMENT_PLACE = "this place given to a `var` parameter", Some("FN-15"), None;
    VALUE_CALL_PACK = "a call of a function with a pack", Some("GEN-10"), None;
    RECURSIVE_DEFAULT = "a default that leaves itself out", None, None;
    MISSING_CALL_ARGUMENT = "a call that leaves out `{}`", Some("UNIT-8"), None;
    NATIVE_PROVIDER = "a provider of the native {} `{}`{}", Some("NATIVE-7"), Some(2106);
    NATIVE_CANDIDATE = "the candidate `{}`", Some("NATIVE-7"), None;
    NO_RESULT_TEMPLATE_ARGUMENT = "a generic argument with no result", Some("GEN-2"), None;
    CONSTANT_TEMPLATE_ARGUMENT = "the generic argument `{}`", Some("GEN-13"), None;
    DEFAULT_FAILURE = "a default that propagates a failure", Some("UNIT-8"), None;
    CALLABLE_TOTAL_LIMIT = "a function argument to `{}` whose specialization would take the total above {} copied nodes", Some("FN-17"), None;
    CALLABLE_SIZE_LIMIT = "a function argument to `{}` whose specialization copies more than {} nodes", Some("FN-17"), None;
    CALLABLE_DEPTH_LIMIT = "a function argument to `{}` with a specialized body deeper than {} nodes", Some("FN-17"), None;
    CALLABLE_GROWTH_LIMIT = "a function argument to `{}` with more than {} deeper specializations on one call chain", Some("FN-17"), None;
    FORMAT_PATTERN = "a format call without a pattern", Some("FMT-2"), None;
    UNRESOLVED_FORMAT_PATTERN = "a format pattern whose text is not known here", Some("FMT-2"), None;
    UNCHECKED_FORMAT_PATTERN = "an unchecked format pattern", Some("FMT-2"), None;
    FORMAT_NOT_VALID_OPTION = "a format call without its not_valid option", Some("FMT-8"), None;
    FORMAT_TICKED_OPTION = "a format call without its ticked option", Some("FMT-8"), None;
    UNCHECKED_FORMAT_PLACE = "an unchecked format place", Some("FMT-4"), None;
    UNCHECKED_CHRONO_SPECIFIER = "an unchecked chrono specifier", Some("FMT-7"), None;
    TEXT_CONVERSION = "the text conversion of `{}`", Some("FMT-5"), None;
    FORMAT_CYCLE_CONTEXT = "an {engine_time} format place without a lifted node's cycle context", Some("FMT-9"), None;
    ENUM_FROM_VALUE = "an enum's member made from a value", Some("TYPE-7"), None;
    STRUCT_CONSTRUCTION = "this construction", Some("TYPE-5"), None;
    UNKNOWN_STRUCT_ARGUMENT = "an argument given to no field", Some("TYPE-5"), None;
    GENERIC_FIELD_DEFAULT = "a default of a generic struct's field", Some("TYPE-5"), Some(2871);
    MISSING_STRUCT_ARGUMENT = "a construction that leaves out `{}`", Some("TYPE-5"), None;
    STRUCT_FIELD = "this field", Some("TYPE-3"), None;
    DELTA_PROPERTY = "this property of a delta", Some("TYPE-16"), None;
    VALUE_PROPERTY = "this property", None, None;
    DELTA_CONSTRUCTION = "this delta", Some("TYPE-16"), None;
    UNKNOWN_DELTA_ARGUMENT = "an argument given to no property", Some("TYPE-16"), None;
    LIST_CONVERSION = "this conversion", Some("TYPE-10"), None;
    STRUCT_DECLARATION = "a struct", Some("TYPE-3"), None;
    RECURSIVE_STRUCT = "a struct that holds itself", Some("TYPE-6"), Some(1357);
    STRUCT_GENERIC_PARAMETER = "a generic parameter of this kind of a struct", Some("GEN-2"), None;
    STORED_GENERIC_TYPE_LIMIT = "a struct whose stored generic types exceed compiler limits", Some("GEN-2"), None;
    ABSTRACT_STRUCT_FIELD_NAME = "an abstract struct with a field of its own name", Some("TYPE-3"), None;
    VALUE_LIST_COMPREHENSION = "this list comprehension", Some("EXPR-9"), None;
    LIST_COMPREHENSION_SIZE = "a list comprehension with an unresolved fixed size", Some("TYPE-10"), None;
    CHILD_OPERATION = "`{}` of a child", Some("END-8"), None;
    ADAPTOR_BODY = "an adaptor with no body", Some("SVC-10"), None;
    CHECKED_DELTA_READ = "this read of a delta into a `result`", Some("ERR-14"), None;
    CHECKED_WINDOW_READ = "this read of a window into a `result`", Some("ERR-14"), None;
    CHILD_DESIGNATION = "a designation of this child", Some("TIME-10"), None;
    CHILD_ENDPOINT_BINDING = "this child endpoint binding", Some("END-8"), None;
    DELTA_PAYLOAD_CELL = "a payload cell in an expectation of a delta result", Some("TYPE-16"), None;
    ENDPOINT_OPERAND = "`{}` of this", None, None;
    ENDPOINT_OPERATION = "`{}` here", None, None;
    ENDPOINT_VIEW = "this endpoint", None, None;
    ENTRY_OPERATION = "`{}` of a dictionary's entry", Some("END-8"), None;
    EVAL_CALL = "an eval of this", Some("TST-5"), None;
    EVAL_INPUT = "an input of this eval", Some("TST-5"), None;
    FIELD_OPERATION = "`{}` of a field", Some("END-8"), None;
    GUARD_STATEMENTS = "a handler's condition that runs statements before it", Some("TIME-3"), None;
    INJECTION = "an injected `{}`", Some("CAP-1"), None;
    MIXED_DESIGNATION = "an input designated whole and by a position in one node", Some("TIME-10"), None;
    MODIFIED_NONE_BESIDE = "`modified([])` beside another `modified` selector", Some("TIME-3"), None;
    MODIFIED_NONE_VALUE = "`modified([])` as a value", Some("TIME-3"), None;
    NARROWED_INPUT_READ = "a read of an input narrowed by a test", Some("TIME-1"), None;
    NESTED_ENTRY = "an entry of a dictionary's entry", Some("END-8"), None;
    NODE_RETURN = "a `return` with a value here", Some("TIME-7"), None;
    NODE_STATEMENT = "this statement of a node", Some("FN-2"), None;
    OUT_ASSIGNMENT = "this assignment to `out`", Some("TIME-7"), None;
    OUT_CHILD_ASSIGNMENT = "this assignment to a part of `out`", Some("TIME-7"), None;
    OUT_PART_ASSIGNMENT = "an assignment to a part of `out`", Some("TIME-7"), None;
    OUT_PART_READ = "a read of a part of `out`", Some("TIME-7"), None;
    OUT_READ = "a read of `out`", Some("TIME-7"), None;
    OWN_WINDOW_ARGUMENT = "a native call that borrows a node's own window result in its `when`", Some("TYPE-11"), None;
    OWN_WINDOW_SELECTION = "a handler that selects on a node's own window result", Some("TYPE-11"), None;
    PARAMETER_ORDER = "a temporal function whose locals are not its parameters first", None, None;
    POSITION_DESIGNATION = "a designation of a position of a list", Some("TIME-10"), None;
    REMOVED_VALUE = "this `removed_value`", Some("TYPE-11"), None;
    RUN_CONFIGURATION_FIELD = "this field of a run's configuration", Some("RUN-6"), None;
    RUN_INPUT = "an input of this run", Some("RUN-2"), None;
    RUN_STATEMENT = "this application's run statement", Some("RUN-2"), None;
    SOURCE_INJECTION = "an injected `{}` in a source", Some("SOURCE-1"), None;
    SOURCE_REFERENCE_RESULT = "a `ref` result of a source", Some("FN-16"), None;
    TEMPORAL_FUNCTION_BODY = "a temporal function with no body", Some("FN-2"), None;
    TEMPORAL_FUNCTION_PHASE = "a temporal function with no HGL body", Some("FN-2"), None;
    TEST_BLOCK = "a test with no block", Some("TST-1"), None;
    TIMED_TRACE = "this timed trace", Some("TST-5"), None;
    UNFOLLOWED_DESIGNATION = "this designation", Some("TIME-10"), None;
    UNPLANNED_TRACE = "this trace", Some("TST-5"), None;
    VALID_GUARD = "a handler that requires this valid", Some("TIME-3"), None;
}

/// A named reason with the values its diagnostic displays at this site.
pub(super) struct Refusal<'a> {
    reason: &'a Reason,
    details: &'a [&'a dyn Display],
}

impl Refusal<'_> {
    /// The report of this refusal at `at`.
    pub(super) fn report(&self, at: Location) -> Diagnostic {
        self.reason
            .report("hgraph", codes::UNSUPPORTED, at, self.to_string())
    }
}

impl<'a> From<&'a Reason> for Refusal<'a> {
    fn from(reason: &'a Reason) -> Self {
        with(reason, &[])
    }
}

/// Supplies a value for each `{}` in the reason's wording, in order.
pub(super) fn with<'a>(reason: &'a Reason, details: &'a [&'a dyn Display]) -> Refusal<'a> {
    Refusal { reason, details }
}

impl Display for Refusal<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = self.reason.text.split("{}");
        for detail in self.details {
            f.write_str(parts.next().ok_or(fmt::Error)?)?;
            write!(f, "{detail}")?;
        }
        f.write_str(parts.next().ok_or(fmt::Error)?)?;
        if parts.next().is_some() {
            return Err(fmt::Error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    use hgl_lower::reasons::{EACH, RUNS, SELECTION, WIRE};
    use proc_macro2::{Spacing, TokenStream, TokenTree};

    // Check the catalogue in both directions so stale entries and
    // uncatalogued names cannot escape the tracker check.
    #[test]
    fn catalogues_match_their_refusal_sites() {
        let target = [
            include_str!("activity.rs"),
            include_str!("apps.rs"),
            include_str!("endpoints.rs"),
            include_str!("keyed.rs"),
            include_str!("lifecycle.rs"),
            include_str!("nodes.rs"),
            include_str!("references.rs"),
            include_str!("scheduling.rs"),
            include_str!("statements/hooks.rs"),
            include_str!("structs.rs"),
            include_str!("tests.rs"),
            include_str!("values.rs"),
            include_str!("expectations.rs"),
            include_str!("given.rs"),
            include_str!("graphs.rs"),
            include_str!("dispatch.rs"),
            include_str!("graphs/children.rs"),
            include_str!("lifting.rs"),
            include_str!("mapping.rs"),
            include_str!("natives.rs"),
            include_str!("reduction.rs"),
            include_str!("types.rs"),
            include_str!("forms.rs"),
            include_str!("expressions.rs"),
            include_str!("statements.rs"),
            include_str!("calls.rs"),
            include_str!("described.rs"),
            include_str!("equality.rs"),
            include_str!("formatting.rs"),
            include_str!("lists.rs"),
            include_str!("provider.rs"),
            include_str!("composites.rs"),
            include_str!("composites/collections.rs"),
            include_str!("composites/construction.rs"),
            include_str!("composites/layouts.rs"),
            include_str!("control.rs"),
            include_str!("nullables.rs"),
            include_str!("services.rs"),
            include_str!("channels.rs"),
            include_str!("windows.rs"),
        ];
        check_sites(CATALOGUE, target);
        // A writer that refuses with a reason of lowering names it through an
        // alias of that catalogue, `lowering::NAME`: it is one of lowering's.
        let mut borrowed = BTreeSet::new();
        for source in target {
            references(
                source.parse().expect("Rust source"),
                &["lowering", "lower"],
                &mut borrowed,
            );
        }
        assert!(borrowed.contains("COLLECTION_CALL"));
        let lowering: BTreeSet<_> = [WIRE, RUNS, SELECTION, EACH]
            .into_iter()
            .flatten()
            .map(|reason| reason.name.to_string())
            .collect();
        assert!(borrowed.is_subset(&lowering), "{borrowed:?}");
        check_sites(
            WIRE,
            [
                include_str!("../../../hgl_lower/src/statement.rs"),
                include_str!("../../../hgl_lower/src/choice.rs"),
                include_str!("../../../hgl_lower/src/wire.rs"),
                include_str!("../../../hgl_lower/src/wire/calls.rs"),
                include_str!("../../../hgl_lower/src/wire/comprehension.rs"),
                include_str!("../../../hgl_lower/src/wire/dispatch.rs"),
                include_str!("../../../hgl_lower/src/wire/mapping.rs"),
                include_str!("../../../hgl_lower/src/wire/lifting.rs"),
                include_str!("../../../hgl_lower/src/wire/capture.rs"),
                include_str!("../../../hgl_lower/src/wire/children.rs"),
            ],
        );
        check_sites(RUNS, [include_str!("../../../hgl_lower/src/runs.rs")]);
        check_sites(
            SELECTION,
            [include_str!("../../../hgl_lower/src/selection.rs")],
        );

        check_sites(
            EACH,
            [
                include_str!("../../../hgl_lower/src/each.rs"),
                include_str!("../../../hgl_lower/src/each/returns.rs"),
            ],
        );
    }

    /// Adds each `NAME` that the code of `stream` writes as `MODULE::NAME`, with
    /// a module of `modules`, the arguments of macros included. A comment is no token, and a string
    /// or a documentation comment is one literal, so neither counts.
    fn references(stream: TokenStream, modules: &[&str], found: &mut BTreeSet<String>) {
        let tokens: Vec<_> = stream.into_iter().collect();
        for tree in &tokens {
            if let TokenTree::Group(group) = tree {
                references(group.stream(), modules, found);
            }
        }
        for path in tokens.windows(4) {
            if let [
                TokenTree::Ident(module),
                TokenTree::Punct(first),
                TokenTree::Punct(second),
                TokenTree::Ident(name),
            ] = path
                && modules.contains(&module.to_string().trim_start_matches("r#"))
                && first.as_char() == ':'
                && first.spacing() == Spacing::Joint
                && second.as_char() == ':'
            {
                let name = name.to_string();
                let name = name.trim_start_matches("r#");
                // A constant's name: `reasons::with` is a function.
                if !name.contains(|c: char| c.is_ascii_lowercase()) {
                    found.insert(name.to_owned());
                }
            }
        }
    }

    /// A reason that only a comment or a string names has no site (#1516).
    #[test]
    fn only_code_references_a_reason() {
        let source = r##"
            //! `reasons::MODULE`
            /// Refuses with [`reasons::DOCUMENTED`].
            fn site() {
                // reasons::COMMENTED, /* reasons::NESTED */
                let text = "reasons::QUOTED";
                let raw = r#"reasons::RAW"#;
                refuse(reasons::with(&reasons::USED, &[]));
                refuse!(at, emit::reasons::IN_A_MACRO_2);
                refuse(&r#reasons::LOOP_SIZE);
                refuse(&reasons::r#RAW_NAME);
            }
        "##;
        let mut found = BTreeSet::new();
        references(source.parse().unwrap(), &["reasons"], &mut found);
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            ["IN_A_MACRO_2", "LOOP_SIZE", "RAW_NAME", "USED"]
        );
    }

    fn check_sites<'a>(catalogue: &[&Reason], sources: impl IntoIterator<Item = &'a str>) {
        let mut referenced = BTreeSet::new();
        for source in sources {
            references(
                source.parse().expect("Rust source"),
                &["reasons"],
                &mut referenced,
            );
        }
        let names: BTreeSet<_> = catalogue
            .iter()
            .map(|reason| reason.name.to_string())
            .collect();
        assert_eq!(names.len(), catalogue.len(), "duplicate refusal reason");
        assert_eq!(names, referenced);
    }

    // The caller supplies current issue numbers from the tracker. Ordinary
    // workspace tests can run offline and without tracker credentials.
    #[test]
    #[ignore = "requires a current HGL_OPEN_COMPILER_ISSUES list from the issue tracker"]
    fn refusal_reasons_track_open_issues() {
        let open = std::env::var("HGL_OPEN_COMPILER_ISSUES")
            .expect("space-separated open compiler issue numbers");
        let open: BTreeSet<u32> = open
            .split_whitespace()
            .map(|n| n.parse().expect("an issue number"))
            .collect();
        for reason in CATALOGUE
            .iter()
            .chain(SELECTION)
            .chain(EACH)
            .chain(WIRE)
            .chain(RUNS)
        {
            if let Some(issue) = reason.issue {
                assert!(
                    open.contains(&issue),
                    "{} refers to closed or missing issue #{issue}",
                    reason.name
                );
            }
        }
    }
}
