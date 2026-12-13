//! Stage 3 of the compiler: analysis.
//!
//! ```text
//! (parser) --> syntax trees --[analyse]--> analysed program --> (optimiser, transpilers)
//! ```
//!
//! The parser says what the source *is*: this is a function, that is an
//! import. The analyser says what it *means*, and rejects source that
//! means nothing: a name bound twice, an import of a declaration that is
//! not there. It works on a whole program, every file of every module at
//! once, because the answers cross files.
//!
//! # What is built so far
//!
//! The program's modules, what each declares, what each name in it is
//! bound to, what each type written in it means, and the typed body of
//! each function and test.
//!
//! * `assemble` groups the files into modules by the `module` line of
//!   each (UNIT-1);
//! * `declare` lists what each module declares, builds its declaration
//!   scope and its test scope, and rejects a name declared twice (UNIT-5,
//!   UNIT-12, TST-1, TST-2, NATIVE-2);
//! * `imports` finds what each `use` line names, and rejects a missing
//!   or private declaration and a cycle of imports (UNIT-2, UNIT-3), then
//!   finds the operator of each `impl fn` (GEN-4);
//! * `resolve` walks every signature, body, type and constraint, finds
//!   the one binding each name has in scope (UNIT-10), and rejects a
//!   binding that takes a name already there (UNIT-12);
//! * `forms` rejects the forms of a declaration that the grammar admits
//!   and a rule does not: a pack with a default, a hook a native
//!   implementation cannot have (FN-8, NATIVE-3);
//! * `phases` says of each temporal function whether its body describes
//!   composition, a graph, or runtime, a node (FN-2), and checks that a
//!   node's body is its declarations and then its hooks (FN-2, TIME-3,
//!   TIME-5, TIME-7);
//! * `read` turns every written type into a [`Type`], records each
//!   declaration's signature or fields, rejects a type made of what its
//!   place does not admit (UNIT-4, TYPE-10, TYPE-11, TYPE-12, TYPE-14,
//!   GEN-2), and settles whether each generic parameter is a type or a
//!   value, checking each generic argument against that (GEN-13,
//!   GEN-14);
//! * `declared` reads the declarations against one another: a struct's
//!   parents and fields, the structs that hold themselves, and an
//!   enum's numbering (TYPE-3, TYPE-4, TYPE-6, TYPE-7);
//! * `signatures` checks each callable's signature with its types read:
//!   a generic value parameter's default is of its type, and an option
//!   is one kind across an operator's candidates (GEN-13, GEN-6);
//! * `documentation` checks that a documentation comment's `Args:` and
//!   `Type Args:` keys name the declaration's parameters and generic
//!   parameters (SDOC-3), and records nothing (SDOC-6);
//! * `values` types the body of every value function, node, source,
//!   graph and test, and writes each down as a [`hir::Body`] for the
//!   stages after this one;
//! * `cycles` rejects a constant whose value depends on itself, read
//!   from the typed program (UNIT-13);
//! * `store_keys` rejects a key of the global store used with two
//!   types in one program, read from the typed program (TIME-8).
//!
//! The repository's `docs/rules.md` says what each pass leaves of each
//! rule.
//!
//! # The prelude
//!
//! Every module sees the public declarations of core's mandatory module,
//! `core`, without importing them (UNIT-11). When the program has that
//! module, a name nothing nearer binds is bound to its public
//! declaration of the name, and a name nothing binds is rejected
//! (UNIT-10, `name.unknown`). In a program given without core's module
//! no prelude is known, and such a name is not reported: it is listed
//! in [`Module::prelude_names`].
//!
//! # Like every stage
//!
//! [`analyse`] reads the parser's output and the diagnostics sink and
//! nothing else, reports every problem it finds, and gives a program for
//! any input: a declaration the parser could not read whole is left out
//! and the rest is analysed.

mod assemble;
mod body;
pub mod call_inputs;
pub mod canonical;
mod const_inputs;
mod constant;
mod cycles;
mod declare;
mod declared;
mod documentation;
mod error_codes;
pub mod formatting;
mod forms;
pub mod hir;
mod imports;
mod instance;
pub mod instance_set;
mod key_types;
pub use const_inputs::{ConstInput, ConstInputFault};
pub use instance::InstanceInputs;
pub use instance_set::{Instance, InstanceId, InstanceKey, InstanceSet, InstanceState};
pub use monomorphise::{CallableLimit, CallableLimits, Monomorphised, monomorphise};
mod laws;
mod lookup;
pub mod monomorphise;
pub mod obligations;
pub mod pack_slots;
mod phases;
mod program;
mod read;
mod resolve;
mod signals;
mod signatures;
mod store_keys;
#[cfg(test)]
mod syntax;
mod test_candidates;
pub use test_candidates::TestCandidateScope;
mod layout_queries;
pub use layout_queries::LayoutApplications;
mod type_values;
pub use type_values::TypeStorageLimit;
mod typed_dump;
/// Test instrumentation: the body tree of `files` as text (#1437). The
/// full view adds every origin record.
#[doc(hidden)]
pub fn dump_body_tree(files: &[ParsedFile], full: bool) -> String {
    let built = body::build(files);
    let view = if full {
        body::dump::View::Full
    } else {
        body::dump::View::Compact
    };
    body::dump::store(&built.store, view)
}
/// Test instrumentation: what `files` lower to that a clean parse must
/// not (#1468): each `Recovered` origin, `Missing` origin, gap at a
/// written node, and name token no term or binder holds, one line each,
/// as `file:line:column form fault: "text"`.
#[doc(hidden)]
pub fn body_tree_lowering_faults(files: &[ParsedFile]) -> Vec<String> {
    let built = body::build(files);
    body::clean::faults(&built.store)
        .into_iter()
        .map(|fault| {
            let body = built.store.owner(fault.owner);
            let source = &built.store.files[body.key.file as usize].source;
            let what = match &fault.kind {
                body::clean::FaultKind::Recovered => "recovered".to_string(),
                body::clean::FaultKind::Missing => "missing".to_string(),
                body::clean::FaultKind::Gap => "gap".to_string(),
                body::clean::FaultKind::Unheld(name) => format!("unheld name `{name}`"),
            };
            let text: String = source
                .slice(fault.span)
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(60)
                .collect();
            format!(
                "{}:{} {} {what}: {text:?}",
                source.name(),
                source.line_col(fault.span.start),
                fault.form.name(),
            )
        })
        .collect()
}
/// Test instrumentation: the typed program as text for `diff -u` (#1437).
pub use typed_dump::{dump_owner, dump_payload, dump_typed_bodies};
mod types;
mod values;

use std::sync::Arc;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_parser::SyntaxNode;
use hgl_parser::documentation::RunnableExample;
use hgl_source::{FileId, Span};

pub use declared::substitute_within;
pub use program::{
    Binding, Decision, Declaration, DeclarationKind, DependentPack, Import, ImportKind, LocalKind,
    Module, ModuleFile, NameUse, OperatorRef, Phase, PreludeName, Program, RUN_CONFIG, Role, Test,
};
pub use types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, EnumMember, EnumOf, EnumType, Field,
    FieldRef, FunctionParameter, FunctionType, GenericKind, GenericParameter, InstantiationRequest,
    Member, MemberOf, NamedKind, Pack, Parameter, ReflectedPack, Scalar, Signature, StructType,
    TraceStyle, Type, WrittenType,
};

/// The most instances of one generic declaration that one call is
/// followed to: of those the call makes, through the instance it calls
/// and each one those call in turn, each counted once. GEN-13: "Where the
/// instances of one declaration never end when the program is compiled,
/// the program rejects ... an implementation has a bound on the instances
/// of one declaration, and rejects the program where they pass it", as
/// `climb<N + 1>` in `climb<const N: i64>` makes them. The analyser
/// rejects a call whose instances go past this many
/// (`generic.instance_limit`, proposed), and tells the `requires` and
/// the generic arguments of no more; a target makes no more from one call
/// either, and reports a call of one it does not write. So neither stage
/// runs without end.
pub const INSTANCES: usize = 4096;

/// The time limit of an integration test that writes none: one minute.
/// TST-17: an integration test "is time-bound: it runs within a time
/// limit by the host clock, the duration `@timeout(5s)` gives on the line
/// before it, or one minute where none is written" ([`Test::timeout`]).
pub const INTEGRATION_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The diagnostic codes this stage reports.
///
/// Those directly in this module are codes of the specification's
/// diagnostic catalogue, so an `expect-error` annotation can expect them
/// (TST-12). Those in [`codes::local`] are this compiler's own, for
/// rejections the catalogue has no row for yet. The analyser's tests
/// check each diagnostic's category and code against the catalogue, or
/// against [`codes::local::ALL`].
pub mod codes {
    /// A module has a second unnamed file (UNIT-1).
    pub const MODULE_DUPLICATE_UNNAMED: &str = "module.duplicate_unnamed";
    /// Two files of a module have the same part name (UNIT-1).
    pub const MODULE_DUPLICATE_PART: &str = "module.duplicate_part";
    /// A `use` line stands after a declaration of its file (UNIT-2).
    pub const IMPORT_MISPLACED: &str = "import.misplaced";
    /// A `use` line names a module that no file declares (UNIT-2).
    pub const IMPORT_UNKNOWN_MODULE: &str = "import.unknown_module";
    /// A selective import names nothing the module declares (UNIT-2).
    pub const IMPORT_UNKNOWN_NAME: &str = "import.unknown_name";
    /// A selective import names a declaration that is not public
    /// (UNIT-2, UNIT-3).
    pub const IMPORT_PRIVATE: &str = "import.private";
    /// Modules import one another (UNIT-3).
    pub const IMPORT_CYCLE: &str = "import.cycle";
    /// A binding takes a name that is already bound where it stands
    /// (UNIT-5, UNIT-12, TST-2, NATIVE-2).
    pub const NAME_DUPLICATE: &str = "name.duplicate";
    /// Two tests of a module have the same name (TST-2).
    pub const TEST_DUPLICATE_NAME: &str = "test.duplicate_name";
    /// A declaration in an unnamed test context is marked `export`
    /// (TST-1).
    pub const TEST_EXPORT: &str = "test.export";
    /// An `impl fn` stands in an unnamed test context (TST-1).
    pub const TEST_IMPLEMENTATION: &str = "test.implementation";
    /// A candidate, `impl fn` or `impl const fn`, native or not, names
    /// no operator (GEN-4).
    pub const IMPL_UNKNOWN_OPERATOR: &str = "impl.unknown_operator";
    /// A candidate declares as a parameter an option that another
    /// candidate of its operator declares as a generic value parameter
    /// (GEN-6).
    pub const IMPL_OPTION_KIND: &str = "impl.option_kind";
    /// An earlier property clause of the operator names the same domain
    /// (GEN-9).
    pub const PROPERTY_DUPLICATE: &str = "property.duplicate";
    /// A candidate declares a fixed parameter in its operator's pack slot (GEN-6).
    pub const IMPL_PACK: &str = "impl.pack";
    /// A candidate disagrees with a parameter in its operator's declaration (GEN-6).
    pub const IMPL_PARAMETER: &str = "impl.parameter";
    /// A candidate's result disagrees with its operator's result for its parameters (GEN-6).
    pub const IMPL_RESULT: &str = "impl.result";
    /// A candidate's parameter types fall outside its operator's stated type set (GEN-6).
    pub const IMPL_REQUIRES: &str = "impl.requires";
    /// A native implementation completes no declaration (NATIVE-2).
    pub const NATIVE_MISSING_DECLARATION: &str = "native.missing_declaration";
    /// A local is used before the statement that declares it (UNIT-6).
    pub const NAME_USED_BEFORE_DECLARATION: &str = "name.used_before_declaration";
    /// A declaration outside the tests uses one declared for them
    /// (TST-2).
    pub const NAME_TEST_ONLY: &str = "name.test_only";
    /// An anonymous function uses a `var`, `state`, `cache` or injected
    /// capability of the function around it (FN-14).
    pub const NAME_CAPTURED: &str = "name.captured";
    /// A default reads a parameter of its declaration or a field of its
    /// struct (UNIT-7).
    pub const DEFAULT_FORMAL_ARGUMENT: &str = "default.formal_argument";
    /// A module alias is used without `::name` after it (UNIT-2).
    pub const ALIAS_UNQUALIFIED: &str = "alias.unqualified";
    /// The name before `::` is not a module alias of its file (UNIT-2).
    pub const ALIAS_UNKNOWN: &str = "alias.unknown";
    /// A name that nothing in scope binds (UNIT-10).
    pub const NAME_UNKNOWN: &str = "name.unknown";
    /// A function declared with a reserved activation form's name (UNIT-10).
    pub const NAME_RESERVED: &str = "name.reserved";
    /// A function-typed binding hides a function or operator (UNIT-12).
    pub const NAME_HIDES_FUNCTION: &str = "name.hides_function";
    /// A generic type's name stands before a `<` that does not open its
    /// arguments (GEN-14).
    pub const GENERIC_INVALID_APPLICATION: &str = "generic.invalid_application";
    /// A pack parameter has a default (FN-8).
    pub const PACK_DEFAULT: &str = "pack.default";
    /// A pack parameter is marked `const` (FN-8).
    pub const PACK_CONST: &str = "pack.const";
    /// A fixed parameter follows a pack (FN-8).
    pub const PACK_ORDER: &str = "pack.order";
    /// `...{Name}` names no type pack of its declaration (FN-8).
    pub const PACK_UNDECLARED: &str = "pack.undeclared";
    /// A second positional pack or a second named pack in one declaration (FN-8).
    pub const PACK_DUPLICATE: &str = "pack.duplicate";
    /// A native const implementation has a lifecycle hook (NATIVE-3).
    pub const NATIVE_CONST_HOOK: &str = "native.const_hook";
    /// A native implementation has `start;` or `stop;` and no `when;`
    /// (NATIVE-3).
    pub const NATIVE_HOOK_WITHOUT_WHEN: &str = "native.hook_without_when";
    /// A native implementation has a second `start;` or `stop;`
    /// (NATIVE-3).
    pub const NATIVE_DUPLICATE_HOOK: &str = "native.duplicate_hook";
    /// An `inject` names something that is not a capability (TIME-8).
    pub const INJECT_UNKNOWN_CAPABILITY: &str = "inject.unknown_capability";
    /// `inject out` in a function that declares no result (TIME-7).
    pub const INJECT_OUT_WITHOUT_RESULT: &str = "inject.out_without_result";
    /// A call of a native type's name, which no call constructs
    /// (NATIVE-6).
    pub const CALL_NOT_CALLABLE: &str = "call.not_callable";
    /// A capability retained, or a capability type written where one
    /// would be (TIME-8).
    pub const CAPABILITY_AS_VALUE: &str = "capability.as_value";
    /// `alarm` and `scheduler` injected in one node (TIME-8).
    pub const INJECT_ALARM_AND_SCHEDULER: &str = "inject.alarm_and_scheduler";
    /// `inject run_config` in a function, or in a test that is no
    /// integration test (RUN-6).
    pub const INJECT_POSITION: &str = "inject.position";
    /// A configuration in braces on an `inject` of a capability that is
    /// not `run_config` (RUN-6).
    pub const INJECT_CONFIGURATION: &str = "inject.configuration";
    /// `scheduled()` in a node that injects neither `scheduler` nor
    /// `alarm` (TIME-9).
    pub const INJECT_NO_SCHEDULER: &str = "inject.no_scheduler";
    /// `scheduled()` in `start` or `stop` (TIME-9).
    pub const SCHEDULED_LIFECYCLE: &str = "scheduled.lifecycle";
    /// `scheduled()` in a value function, a graph or a test, which has
    /// no schedule of its own (FN-9, TIME-9). The catalogue row is proposed.
    pub const SCHEDULED_OUTSIDE_NODE: &str = "scheduled.outside_node";
    /// A wake asked of the scheduler or the alarm with a `duration` the
    /// compiler sees, that is not more than zero, other than a zero in
    /// `start` (TIME-8). Where the program runs such a wake fails with
    /// the execution code `schedule.non_positive_duration`.
    pub const SCHEDULE_DURATION_BOUNDS: &str = "schedule.duration_bounds";
    /// `endpoint<T>` other than as the whole type of a native value
    /// function's parameter (TYPE-12).
    pub const ENDPOINT_POSITION: &str = "endpoint.position";
    /// A node's construct inside a block of a temporal function
    /// (TIME-3, TIME-5).
    pub const NODE_NESTED: &str = "node.nested";
    /// A node's construct in a `const fn` (FN-1, FN-2).
    pub const NODE_IN_VALUE_FUNCTION: &str = "node.in_value_function";
    /// A `state`, `cache` or `inject` after a hook (TIME-5).
    pub const NODE_DECLARATION_ORDER: &str = "node.declaration_order";
    /// A second `start` or a second `stop` (TIME-5).
    pub const NODE_DUPLICATE_HOOK: &str = "node.duplicate_hook";
    /// A statement of a node's body that is no declaration and no hook
    /// (FN-2).
    pub const NODE_STATEMENT: &str = "node.statement";
    /// A node's construct or a `return` in a test (TST-3).
    pub const TEST_STATEMENT_PHASE: &str = "test.statement_phase";
    /// `assert raises(...)` given what is no literal catalogued
    /// execution code (TST-10).
    pub const TEST_RAISES_CODE: &str = "test.raises_code";
    /// A second `errors` block, a code written twice in one, a code of the
    /// catalogue's execution codes, or a code a module it imports
    /// declares (ERR-16).
    pub const ERROR_CODE_DUPLICATE: &str = "error_code.duplicate";
    /// A string-literal `code` of `error(...)` that is no accepted code of
    /// its module (ERR-4, ERR-16).
    pub const ERROR_CODE_UNKNOWN: &str = "error_code.unknown";
    /// Eval's call is of no function of a module (TST-5).
    pub const EVAL_TARGET: &str = "eval.target";
    /// The value of an eval of an outputless target is bound or
    /// compared (TST-8).
    pub const EVAL_NO_RESULT: &str = "eval.no_result";
    /// `_` in a timed trace, or outside a trace of a test (EXPR-8,
    /// TST-7).
    pub const TRACE_PLACEHOLDER: &str = "trace.placeholder";
    /// Dense and timed traces in one eval, its expectation included
    /// (TST-7).
    pub const TRACE_STYLE: &str = "trace.style";
    /// Constant keys of a timed trace that do not strictly increase
    /// (TST-7).
    pub const TRACE_KEY_ORDER: &str = "trace.key_order";
    /// A trace stored in a field, or given as a temporal argument
    /// outside an eval (TST-3).
    pub const TRACE_ESCAPE: &str = "trace.escape";
    /// A statement a source's shape has no place for (SOURCE-1).
    pub const SOURCE_STATEMENT: &str = "source.statement";
    /// `when` in a source (SOURCE-1).
    pub const SOURCE_WHEN: &str = "source.when";
    /// A temporal parameter of a source (SOURCE-1).
    pub const SOURCE_INPUT: &str = "source.input";
    /// A source with no result arrow (SOURCE-1).
    pub const SOURCE_RESULT: &str = "source.result";
    /// A source's `return` has a value (proposed SOURCE-4).
    pub const SOURCE_RETURN_VALUE: &str = "source.return_value";
    /// A `yield` inside a block or an `if` whose value is used
    /// (proposed SOURCE-4).
    pub const YIELD_IN_VALUE: &str = "yield.in_value";
    /// A `yield` in an anonymous body or a value function (SOURCE-1,
    /// FN-1, FN-14).
    pub const YIELD_OUTSIDE_SOURCE: &str = "yield.outside_source";
    /// A `yield` time of a type other than `duration` or `datetime` (SOURCE-2).
    pub const YIELD_TIME_TYPE: &str = "yield.time_type";
    /// `out` used in `start` or written in `stop`, or a `return` with a
    /// value in either (TIME-7).
    pub const OUT_LIFECYCLE: &str = "out.lifecycle";
    /// A temporal input read, or given to an endpoint operation, in
    /// `start`, or activated/passivated in `stop` (TIME-5).
    pub const INPUT_LIFECYCLE: &str = "input.lifecycle";
    /// A key of the global store that is the run's own (TIME-8).
    pub const STORE_RESERVED_KEY: &str = "store.reserved_key";
    /// A key of the global store used with two types in one program
    /// (TIME-8, core's CAP-6).
    pub const STORE_KEY_TYPE: &str = "store.key_type";
    /// A `use` line names an application (UNIT-14).
    pub const APPLICATION_IMPORT: &str = "application.import";
    /// A declaration of an application is marked `export` (UNIT-14).
    pub const APPLICATION_EXPORT: &str = "application.export";
    /// An application has no run statement, or a second (UNIT-14).
    pub const APPLICATION_RUN_COUNT: &str = "application.run_count";
    /// A run statement stands in a module, or before a declaration of
    /// its application (UNIT-14); `run` is written in a test that is no
    /// integration test (RUN-3).
    pub const RUN_POSITION: &str = "run.position";
    /// A statement of an application that is no `inject` of
    /// `run_config` or of `global_state` and no call of `put` on the
    /// store, or that follows the run statement or precedes a
    /// declaration; and either of those in a module (UNIT-14).
    pub const APPLICATION_STATEMENT: &str = "application.statement";
    /// An application's path is a module's or another application's
    /// (UNIT-14).
    pub const APPLICATION_DUPLICATE_PATH: &str = "application.duplicate_path";
    /// A run statement's call is of no entry (RUN-1).
    pub const RUN_ENTRY: &str = "run.entry";
    /// A configuration on an application's run statement (RUN-6).
    pub const RUN_CONFIGURATION: &str = "run.configuration";
    /// A constant's value depends on itself (UNIT-13).
    pub const CONSTANT_CYCLE: &str = "constant.cycle";
    /// A field or parameter default depends on itself (UNIT-8).
    pub const DEFAULT_CYCLE: &str = "default.cycle";
    /// A module constant or parameter/field default whose evaluation
    /// fails (UNIT-13, UNIT-8, ERR-9).
    /// The catalogue row is proposed.
    pub const CONSTANT_FAILURE: &str = "constant.failure";
    /// An endpoint operation given what is no temporal input of its
    /// function and not `out` (TIME-9).
    pub const ENDPOINT_ARGUMENT: &str = "endpoint.argument";
    /// A payload read under manual admission that no guard dominates
    /// (TIME-4).
    pub const PAYLOAD_UNGUARDED: &str = "payload.unguarded";
    /// The value or the `delta_value` of a `ref` parameter, of a child
    /// of one, or of `out` of a `ref` result, read (FN-16). The
    /// catalogue's row is proposed.
    pub const REF_READ: &str = "ref.read";
    /// The dormant-node warning: `modified([])` in a node that injects
    /// neither `scheduler` nor `alarm`, or whose `start` does not use
    /// the one it injects (TIME-3). It does not reject the source.
    pub const NODE_NO_ACTIVATION: &str = "node.no_activation";
    /// A temporal connection where composition requires a constant
    /// (FN-3).
    pub const CONNECTION_AS_CONSTANT: &str = "connection.as_constant";
    /// A connection assigned to a `var` that holds an ordinary value,
    /// or the reverse (EXPR-4, CTRL-14).
    pub const BINDING_CATEGORY: &str = "binding.category";
    /// A state initializer reads a temporal input (TIME-5).
    pub const STATE_INPUT_READ: &str = "state.input_read";
    /// A cache initializer reads a temporal input (TIME-5, TIME-6).
    /// The catalogue row is proposed.
    pub const CACHE_INPUT_READ: &str = "cache.input_read";
    /// An `Args:` or `Type Args:` key names no parameter or generic
    /// parameter of its declaration (SDOC-3). The catalogue row is proposed.
    pub const DOC_UNKNOWN_KEY: &str = "doc.unknown_key";
    /// A window's size is neither a tick count nor a duration, or its
    /// two sizes are of different kinds (TYPE-11).
    pub const ROLLING_WINDOW_SIZE_KIND: &str = "rolling_window.size_kind";
    /// A window's size is out of bounds (TYPE-11).
    pub const ROLLING_WINDOW_SIZE_BOUNDS: &str = "rolling_window.size_bounds";
    /// An integer literal is outside the `i64` domain: 2^63 with no
    /// minus before it (LEX-7).
    pub const NUMBER_INTEGER_RANGE: &str = "number.integer_range";

    /// A name in a type position is not a type (UNIT-10, GEN-2,
    /// GEN-13).
    pub const TYPE_NOT_A_TYPE: &str = "type.not_a_type";
    /// A `rolling_window`, `atomic` or `signal` where only an ordinary
    /// value type may stand, under a `?` included (TYPE-12, TYPE-14 and
    /// the grammar's `value_type`).
    pub const TYPE_NOT_ORDINARY: &str = "type.not_ordinary";
    /// `delta<T>` of a T that has no delta (TYPE-16).
    pub const DELTA_UNSUPPORTED_SHAPE: &str = "delta.unsupported_shape";
    /// A delta's constructor given a name that is no property of the
    /// delta (TYPE-16).
    pub const DELTA_ARGUMENT_NAME: &str = "delta.argument_name";
    /// A delta's constructor given one property twice (TYPE-16).
    pub const DELTA_DUPLICATE_ARGUMENT: &str = "delta.duplicate_argument";
    /// A constant delta that names one member, key or position both as
    /// added or updated and as removed (TYPE-16).
    pub const DELTA_OVERLAP: &str = "delta.overlap";
    /// A constant position of a list's delta that is negative, or past
    /// a fixed list's bounds (TYPE-16).
    pub const DELTA_INDEX_BOUNDS: &str = "delta.index_bounds";
    /// `signal` somewhere other than the whole type of an input
    /// (TYPE-12).
    pub const SIGNAL_POSITION: &str = "signal.position";
    /// A generic type given the wrong number of arguments, or a
    /// type that takes none given some (GEN-2, GEN-13).
    pub const GENERIC_ARGUMENT_COUNT: &str = "generic.argument_count";
    /// A list's size is not a nonnegative count (TYPE-10).
    pub const LIST_SIZE: &str = "list.size";
    /// A set's element or a dictionary's key is nullable (TYPE-14).
    pub const NULLABLE_KEY: &str = "nullable.key";
    /// A set's element or a dictionary's key is `f64` or holds `f64` at any
    /// depth (TYPE-1).
    pub const KEY_UNSTABLE: &str = "key.unstable";
    /// A cardinality's upper bound is below its lower (GEN-10).
    pub const PACK_CARDINALITY: &str = "pack.cardinality";
    /// A compile-time pack key names no member (GEN-17).
    pub const PACK_NAME: &str = "pack.name";
    /// A struct's parent is not an abstract struct (TYPE-3).
    pub const STRUCT_PARENT: &str = "struct.parent";
    /// A struct lists one parent twice (TYPE-3).
    pub const STRUCT_DUPLICATE_PARENT: &str = "struct.duplicate_parent";
    /// Structs inherit from one another (TYPE-6).
    pub const STRUCT_INHERITANCE_CYCLE: &str = "struct.inheritance_cycle";
    /// A field's type, and so its optionality, differs between two
    /// parents, or between a struct and a parent (TYPE-4).
    pub const FIELD_CONFLICT: &str = "field.conflict";
    /// `name = value` names no field a parent declares (TYPE-4).
    pub const FIELD_NOT_INHERITED: &str = "field.not_inherited";
    /// Two members of a struct have one name (TYPE-4).
    pub const FIELD_DUPLICATE: &str = "field.duplicate";
    /// A field makes its struct hold itself and is not optional, a
    /// descendant removes its null default, or the field gives a struct
    /// of its cycle a type built from a generic parameter (TYPE-6).
    pub const FIELD_RECURSIVE: &str = "field.recursive";
    /// A field that is not optional has a default of null (TYPE-4).
    pub const FIELD_NULL_DEFAULT: &str = "field.null_default";
    /// An enum member's number is not an integer (TYPE-7).
    pub const ENUM_VALUE: &str = "enum.value";
    /// Two members of an enum have one number (TYPE-7).
    pub const ENUM_DUPLICATE_VALUE: &str = "enum.duplicate_value";
    /// An enum's numbering passes the largest `i64` (TYPE-7).
    pub const ENUM_OVERFLOW: &str = "enum.overflow";
    /// Two members of an enum have one name (TYPE-7).
    pub const ENUM_DUPLICATE_MEMBER: &str = "enum.duplicate_member";

    /// A generic parameter is used as a type and as a value (GEN-13).
    pub const GENERIC_KIND_CONFLICT: &str = "generic.kind_conflict";
    /// Nothing in a struct's fields or a constraint says whether a
    /// generic parameter is a type or a value (GEN-13).
    pub const GENERIC_KIND_UNRESOLVED: &str = "generic.kind_unresolved";
    /// A generic argument is a type where the parameter is a value, or
    /// a value where it is a type (GEN-14).
    pub const GENERIC_ARGUMENT_KIND: &str = "generic.argument_kind";
    /// A call leaves a generic parameter of its callee unresolved
    /// (GEN-2, GEN-8).
    pub const GENERIC_UNRESOLVED: &str = "generic.unresolved";
    /// A call makes instances of generic declarations past what this
    /// compiler follows (GEN-13: "an implementation has a bound on the
    /// instances of one declaration, and rejects the program where they
    /// pass it"). The catalogue's row is proposed.
    pub const INSTANCE_LIMIT: &str = "generic.instance_limit";
    /// A call gives a generic value parameter of its callee no
    /// compile-time constant (GEN-8).
    pub const GENERIC_ARGUMENT_CONSTANT: &str = "generic.argument_constant";
    /// A function is called, or a struct applied, with generic
    /// arguments its `requires` does not hold for (GEN-3, GEN-16).
    pub const REQUIRES_UNMET: &str = "requires.unmet";
    /// A test of a requirement that comes, with a negation on the way,
    /// to a candidate whose `requires` it is already testing with the
    /// same types (GEN-16). The catalogue's row is proposed.
    pub const REQUIRES_CYCLE: &str = "requires.cycle";

    /// A value's type is not the type its place requires (EXPR-5),
    /// or `null` stands where the type is not nullable (TYPE-14).
    pub const TYPE_MISMATCH: &str = "type.mismatch";
    /// A dictionary's fallback is not its exact value type (ERR-6).
    pub const LOOKUP_DEFAULT_TYPE: &str = "lookup.default_type";
    /// `ok` or `err` where no complete `result<T, E>` is expected
    /// (ERR-2).
    pub const RESULT_CONTEXT_TYPE: &str = "result.context_type";
    /// `.value` or `.error` of a result no guard has proved a success,
    /// or a failure (ERR-3).
    pub const RESULT_REQUIRED_VARIANT: &str = "result.required_variant";
    /// A result given where its T is expected whose E may not be raised
    /// there: another E than that of a function that gives a
    /// `result<U, E>`, and elsewhere an E that is not `error` (ERR-5).
    pub const RESULT_PROPAGATION_TYPE: &str = "result.propagation_type";
    /// `capture` outside composition, or of what is no temporal call
    /// (ERR-7).
    pub const CAPTURE_PHASE: &str = "capture.phase";
    /// `.value` of a capture whose call has no output (ERR-7).
    pub const CAPTURE_OUTPUT_FIELD: &str = "capture.output_field";
    /// A `var` is read on a path that has given it no value
    /// (EXPR-3).
    pub const BINDING_UNASSIGNED: &str = "binding.unassigned";
    /// A binding that is no `var` is assigned (EXPR-3).
    pub const BINDING_IMMUTABLE: &str = "binding.immutable";
    /// An argument with no name follows a named one (EXPR-2).
    pub const ARGUMENT_ORDER: &str = "argument.order";
    /// A call is given more positional arguments than it has
    /// parameters (EXPR-2), or a constructor is given one (TYPE-5).
    pub const ARGUMENT_UNEXPECTED: &str = "argument.unexpected";
    /// A named argument names no parameter or field (EXPR-2).
    pub const ARGUMENT_UNKNOWN: &str = "argument.unknown";
    /// A parameter or field is given twice (EXPR-2).
    pub const ARGUMENT_DUPLICATE: &str = "argument.duplicate";
    /// A parameter or field with no default is given nothing
    /// (EXPR-2, TYPE-5).
    pub const ARGUMENT_MISSING: &str = "argument.missing";
    /// In a hook or a value function, a `const` parameter given what is
    /// no constant expression (FN-1).
    pub const ARGUMENT_CONSTANT: &str = "argument.constant";
    /// A format-string brace opens or closes no place (FMT-3).
    pub const FORMAT_SYNTAX: &str = "format.syntax";
    /// A format place has no argument (FMT-3, FMT-9).
    pub const FORMAT_ARGUMENT: &str = "format.argument";
    /// No format place takes the argument (FMT-3).
    pub const FORMAT_UNUSED: &str = "format.unused";
    /// The value type does not admit the specifier or mark (FMT-3, FMT-4, FMT-9).
    pub const FORMAT_SPECIFIER: &str = "format.specifier";
    /// A `var` parameter is given what is no place (FN-15).
    pub const ARGUMENT_PLACE: &str = "argument.place";
    /// A `var` parameter of a temporal function, an operator or a
    /// candidate, or one of a capability's type or `endpoint<T>`
    /// (FN-15).
    pub const PARAMETER_VAR: &str = "parameter.var";
    /// `ref` on a parameter or the result of what is no node: a value
    /// function, a graph or an operator (FN-16). The catalogue's row is
    /// proposed.
    pub const REF_POSITION: &str = "ref.position";
    /// A value function calls a temporal function (FN-4).
    pub const CALL_ROLE: &str = "call.role";
    /// An abstract struct is constructed (TYPE-3).
    pub const STRUCT_ABSTRACT: &str = "struct.abstract";
    /// A struct has no field, or an enum no member, of the name
    /// (EXPR-7, TYPE-7).
    pub const MEMBER_UNKNOWN: &str = "member.unknown";
    /// `.member` stands where no enum type is expected (TYPE-7).
    pub const ENUM_CONTEXT: &str = "enum.context_type";
    /// `null` stands where nothing gives it a type (TYPE-14).
    pub const NULL_CONTEXT: &str = "null.context_type";
    /// A sequence's entries give no type, and nothing is expected
    /// of it (EXPR-9).
    pub const SEQUENCE_CONTEXT: &str = "sequence.context_type";
    /// Two entries of a written dictionary have the same constant key (EXPR-9).
    pub const DICT_DUPLICATE_KEY: &str = "dict.duplicate_key";
    /// Two entries of a written set are the same constant (EXPR-9).
    pub const SET_DUPLICATE_MEMBER: &str = "set.duplicate_member";
    /// A call of an operator, by symbol or by name, that no candidate
    /// admits (GEN-5: "No match rejects"; OPS-1, OPS-2 for a symbol's
    /// operands).
    pub const OPERATOR_NO_CANDIDATE: &str = "operator.no_candidate";
    /// A call of an operator that two candidates admit equally (GEN-5:
    /// "tied most-specific candidates are ambiguous").
    pub const OPERATOR_AMBIGUOUS: &str = "operator.ambiguous";

    /// GEN-6: a call can match two declared candidates equally.
    pub const OPERATOR_CANDIDATES_TIE: &str = "operator.candidates_tie";
    /// A sequence literal admits list and set readings at an operator call (GEN-5).
    pub const OPERATOR_SEQUENCE_READING: &str = "operator.sequence_reading";

    /// A parameter that may not be omitted follows one that may
    /// (UNIT-8).
    pub const DEFAULT_ORDER: &str = "default.order";
    /// A tuple's index is no constant, or is outside the tuple
    /// (EXPR-7).
    pub const TUPLE_INDEX: &str = "tuple.index";
    /// A value function that declares a result can reach its end with
    /// no value (FN-7).
    pub const RETURN_MISSING: &str = "return.missing";
    /// A `switch` label has the value of an earlier label (CTRL-6).
    pub const SWITCH_DUPLICATE_LABEL: &str = "switch.duplicate_label";
    /// A `switch` label that is no compile-time constant (CTRL-12,
    /// UNIT-13). The catalogue row is proposed.
    pub const SWITCH_LABEL_CONSTANT: &str = "switch.label_constant";
    /// A `while` with no condition in a value function (CTRL-12).
    pub const WHILE_CONDITION: &str = "while.condition";
    /// A function argument must name a known callable (FN-17).
    pub const FUNCTION_ARGUMENT: &str = "function.argument";

    /// A statement whose judging reads its expressions again more
    /// often than this compiler does for one: an expression that
    /// takes its type from its place is tried for each candidate
    /// (EXPR-5, GEN-5), and those nest. What is past that many is not
    /// judged, and the statement is rejected (`reading.limit`).
    pub const READING_LIMIT: &str = "reading.limit";

    /// A compile-time function used as a runtime value (FN-17).
    pub const FUNCTION_VALUE: &str = "function.value";

    /// A function type writes a positional pack (FN-17, GEN-17).
    pub const PACK_FUNCTION_TYPE: &str = "pack.function_type";

    /// A configuration parameter has a mode FN-18 forbids.
    pub const PARAMETER_CONFIGURATION: &str = "parameter.configuration";

    /// A candidate does not declare one of its operator's configuration parameters (GEN-6).
    pub const IMPL_CONFIGURATION: &str = "impl.configuration";

    /// A property clause names an unresolved generic domain (GEN-9).
    pub const PROPERTY_DOMAIN: &str = "property.domain";

    /// `field_types` given no argument, more than one, or one that
    /// is no name of a type (GEN-10).
    pub const FIELD_TYPES_FORM: &str = "field_types.form";

    /// A named operator requirement is supplied a value or a set
    /// where it supplies types (GEN-16).
    pub const REQUIREMENT_OPERAND: &str = "requirement.operand";

    /// Codes local to this compiler: the specification rejects what
    /// they report and its catalogue has no row for it. Each is
    /// proposed to the specification, and is replaced by the catalogued
    /// code when one is agreed.
    pub mod local {
        /// A return or an assignment to an outer `var` in a graph
        /// loop that still makes a child per member. The pinned CTRL-15
        /// rejects the dynamic sequence instead. See issue #373.
        pub const LOOP_CARRIED: &str = "loop.carried";

        /// `schemas` is supplied something other than one pack operand (GEN-10).
        pub const SCHEMAS_FORM: &str = "schemas.form";

        /// Every local code of this stage.
        pub const ALL: [&str; 2] = [LOOP_CARRIED, SCHEMAS_FORM];
    }
}

/// One parsed file: what the analyser is given for each source file.
#[derive(Debug, Clone)]
pub struct ParsedFile {
    /// The file.
    pub file: FileId,
    /// The root of its syntax tree, as `hgl_parser::parse` gives it for a
    /// whole file.
    pub root: SyntaxNode,
    /// The compiler supplied this file outside the caller's source roots (TST-14).
    pub compiler_supplied: bool,
    /// Declarations and imports to leave out, each named by the bytes
    /// its node covers. The program is analysed as if they were not
    /// written.
    ///
    /// This is how a test runner checks a rejection case: the
    /// declaration that is expected to be rejected is left out of the
    /// program that must be accepted (TST-13).
    pub omit: Vec<Span>,
    /// Runnable documentation fences when analysis includes tests (SDOC-9).
    pub examples: Vec<RunnableExample>,
    /// The file's source text and line table from `hgl_source`, when already
    /// built by the caller. Where `None`, assembly builds one from `root`'s
    /// lossless text through `hgl_source`.
    pub source: Option<Arc<hgl_source::SourceFile>>,
}

impl ParsedFile {
    /// A file with nothing left out.
    pub fn new(file: FileId, root: SyntaxNode) -> ParsedFile {
        ParsedFile {
            file,
            root,
            compiler_supplied: false,
            omit: Vec::new(),
            examples: Vec::new(),
            source: None,
        }
    }

    /// Attaches the [`hgl_source::SourceFile`] already built for this file.
    pub fn with_source(mut self, source: hgl_source::SourceFile) -> ParsedFile {
        self.source = Some(Arc::new(source));
        self
    }

    /// Attaches a shared [`hgl_source::SourceFile`] already built for this file.
    pub fn with_shared_source(mut self, source: Arc<hgl_source::SourceFile>) -> ParsedFile {
        self.source = Some(source);
        self
    }
}

/// A stack size, in bytes, on which analysing source parsed within
/// `limits` does not overflow.
///
/// The analyser reads the tree by calling itself for what is nested: a
/// block inside an `if` inside a block, a member of a member, the `if`
/// of an `else if`. A chain of binary operators is read in a loop and
/// costs none. Measured in an unoptimised build, a level of nesting
/// costs about 12 KiB and a level of tree depth about 6 KiB. This
/// allows near three times that, on top of 1 MiB.
pub fn stack_size(limits: hgl_parser::Limits) -> usize {
    const KIB: usize = 1024;
    // `saturating_*` stops at the largest number instead of wrapping
    // round to a small one when the limits are absurdly large.
    (1024 * KIB)
        .saturating_add(limits.nesting.saturating_mul(32 * KIB))
        .saturating_add(limits.tree_depth.saturating_mul(16 * KIB))
}

/// Analyses a program: every file of every module it is made of.
///
/// The files may be given in any order; the result does not depend on it
/// (UNIT-1). A file whose `module` line the parser could not read belongs
/// to no module and is left out; the parser has reported it.
pub fn analyse(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    analyse_with_test_candidates(files, diagnostics, true)
}

/// Analyse for a production build or run, retaining diagnostics from every body.
/// Test-view instances are kept out of the resulting production units (TST-1).
pub fn analyse_production(files: &[ParsedFile], diagnostics: &mut Diagnostics) -> Program {
    let mut program = analyse_with_test_candidates(files, diagnostics, false);
    test_candidates::omit_test_artifacts(&mut program);
    program
}

fn analyse_with_test_candidates(
    files: &[ParsedFile],
    diagnostics: &mut Diagnostics,
    tests: bool,
) -> Program {
    // The body tree (#1254), built once per owner. Assembly, declaration
    // and resolution read it (slice 2, #1438), and so do the header and
    // phase passes, `forms` to `signatures` (slice 3, #1439), and the type
    // and early constant readers (slice 4, #1440). Typing uses it for
    // ordinary fuel and site lookup (slice 5, #1441). Debug builds check it against
    // the parser's trees on every analysis.
    // `Rc` shares one tree between this function and the program.
    let bodies = std::rc::Rc::new(body::build(files));
    if cfg!(debug_assertions) {
        body::verify(&bodies, files);
    }
    let (mut program, module_files) =
        assemble::assemble(&bodies.store, &bodies.bridge, diagnostics);
    // The typing reads reach the tree through the program, during and
    // after analysis, including when a target asks for an instance.
    program.body_tree = Some(std::rc::Rc::clone(&bodies));
    // Declaration reads each file's omissions, not its tree (#1554).
    let omitted: Vec<&[Span]> = files.iter().map(|file| file.omit.as_slice()).collect();
    for (module, headers) in program.modules.iter_mut().zip(&module_files) {
        debug_assert!(
            module
                .files
                .iter()
                .map(|file| file.header)
                .eq(headers.iter().copied())
        );
        declare::declare(module, &bodies.store, &bodies.bridge, &omitted, diagnostics);
    }
    imports::resolve(&mut program, diagnostics);
    // ERR-16: each module's registry, once the modules it imports are known.
    error_codes::check(&mut program, diagnostics);
    let before_bodies = diagnostics.len();
    resolve::resolve(&mut program, &bodies.store, diagnostics);
    forms::check(&program, &bodies.store, diagnostics);
    phases::classify(&mut program, &bodies.store);
    read::read(&mut program, diagnostics);
    phases::check(&program, &bodies.store, diagnostics);
    declared::check(&mut program, diagnostics);
    signatures::check(&program, &bodies.store, diagnostics, tests);
    documentation::check(&program, &bodies.store, diagnostics);
    values::defer_pack_branch_reports(&mut program, diagnostics, before_bodies);
    let store_key_uses = values::check(&mut program, diagnostics);
    key_types::check_instantiations(&program, diagnostics);
    values::materialize_instantiations(&mut program, diagnostics);
    resolve::warn_hidden_callables(&program, &bodies.store, diagnostics);
    // UNIT-13: asked of the typed program, where each call has the
    // definition it selected.
    cycles::check(&program, diagnostics);
    // TIME-8: "a use of another type in one program rejects", asked of
    // every typed body of the program at once.
    store_keys::key_types(&program, store_key_uses, diagnostics);
    // GEN-2: the instances analysis made; the monomorphisation pass
    // makes the rest a target asks for ([`monomorphise`]).
    program.close_instances();
    diagnostics.publish_warnings();
    // Both representations stay live to here, as they will while readers
    // move to the store. The program keeps the tree: a target's
    // monomorphisation and layout queries type bodies after this.
    drop(bodies);
    program
}

/// An error with a code of the specification's catalogue. It cites the
/// rule that requires it.
fn error(
    category: Category,
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::error(category, Code::Catalogued(code), at, message).with_rule(rule)
}

/// An error with a code of this compiler's own ([`codes::local`]), for a
/// rejection the specification's catalogue has no row for. It cites the
/// rule that requires it.
fn local_error(
    category: Category,
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::error(category, Code::Local(code), at, message).with_rule(rule)
}

/// A warning of the specification's catalogue, which does not reject
/// the source (ERR-1). It cites the rule that says what is warned of.
fn warning(
    category: Category,
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::warning(category, Code::Catalogued(code), at, message).with_rule(rule)
}

/// Core's module as the pinned `hgl_core` declares it, built into the
/// compiler: each file's name for diagnostics, and its text.
///
/// UNIT-11: every module binds core's public declarations with no
/// `use`. Core is the part of the language every program has, so a
/// program is always analysed with core's module: its own where it
/// holds a `module core`, and this one where it does not. Whoever calls
/// [`analyse`] parses these files with the program's and passes them
/// along; the analyser reads only what it is given.
///
/// `include_str!` puts a file's text in the compiler when the compiler
/// is built, so the module is the one at the `spec/hgl_core` pin. A
/// test fails when the pin adds a file this list does not have.
pub const CORE_FILES: [(&str, &str); 16] = [
    (
        "<core>/core/calendar.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/calendar.hgl"),
    ),
    (
        "<core>/core/collection_text.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/collection_text.hgl"),
    ),
    (
        "<core>/core/core.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/core.hgl"),
    ),
    // FMT-5, TYPE-16/18: collection delta text is written in Core HGL.
    (
        "<core>/core/delta_text.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/delta_text.hgl"),
    ),
    // DBG-3, DBG-9: the HGL value candidate uses ordinary const-argument
    // checking and forwards both packs to the format candidate.
    (
        "<core>/core/diagnostics.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/diagnostics.hgl"),
    ),
    (
        "<core>/core/formatting.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/formatting.hgl"),
    ),
    (
        "<core>/core/mapping.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/mapping.hgl"),
    ),
    (
        "<core>/native/capabilities.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/capabilities.hgl"),
    ),
    (
        "<core>/native/endpoints.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/endpoints.hgl"),
    ),
    (
        "<core>/native/formatting.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/formatting.hgl"),
    ),
    (
        "<core>/native/key_sets.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/key_sets.hgl"),
    ),
    (
        "<core>/native/lists.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/lists.hgl"),
    ),
    (
        "<core>/native/mapping.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/mapping.hgl"),
    ),
    (
        "<core>/native/output.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/output.hgl"),
    ),
    (
        "<core>/native/scalar_operators.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/scalar_operators.hgl"),
    ),
    (
        "<core>/native/tenors.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/tenors.hgl"),
    ),
];

/// The contextual names of the result forms (ERR-13): "`ok`, `err`,
/// `is_ok`, `is_err`, and `capture` are contextual names (LEX-10): as
/// the callee of a call each is the form this chapter defines, whatever
/// else is in scope. No declaration, import alias, parameter, or local
/// takes one of them".
pub const RESULT_FORMS: [&str; 5] = ["ok", "err", "is_ok", "is_err", "capture"];

/// The name of the view of a struct's field types, a form of the
/// language (GEN-10).
pub(crate) const FIELD_TYPES: &str = "field_types";

/// The names `inject` may name (TIME-8): "The injectables are `out`,
/// `logger`, `clock`, `scheduler`, `alarm`, `global_state`, and
/// `run_config`; `inject` names no other."
pub const INJECTABLES: [&str; 7] = [
    "out",
    "logger",
    "clock",
    "scheduler",
    "alarm",
    "global_state",
    program::RUN_CONFIG,
];
