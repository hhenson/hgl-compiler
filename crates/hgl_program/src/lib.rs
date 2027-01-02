//! What a program says: the ground, the body tree, the model and the names.
//!
//! ```text
//! (parser) --> syntax trees --[hgl_program: body tree, names]--> [hgl_analyser: types, checks]
//! ```
//!
//! These are layers 1 to 4 of the analyser (`docs/architecture/analyser-layers.md`),
//! a crate of their own so that Cargo refuses a call up from them (#3748). No pass
//! here types an expression: `hgl_analyser` does, and runs the passes. The model that
//! it fills is here all the same: a [`Program`] holds what is declared and what typing
//! finds, and [`program`] names the owner of each field. The stages after the analyser
//! depend on it, not on this crate.
//!
//! * ground: the diagnostic [`codes`], their constructors in this file, and the [`limits`];
//! * body tree: [`body`], what was written and where;
//! * model: [`types`], a `requires` clause as a tree ([`requires`]), the typed
//!   tree [`hir`], [`Program`] and its tables
//!   ([`program_tables`]), what undoes a tentative reading ([`apart`]),
//!   instance identity ([`instance_set`]), and the table of the capabilities
//!   ([`capability`]);
//! * names: [`assemble`] groups files into modules (UNIT-1), [`declare`] lists what
//!   each declares (UNIT-5, UNIT-12), [`imports`] finds what each `use` names
//!   (UNIT-2, UNIT-3), and [`resolve`] the one binding of each name (UNIT-10).
//!
//! An item is `pub` where the analyser or its tests name it, or where a `pub` field or
//! result has its type. Every other is `pub(crate)` or less.

pub mod apart;
pub mod assemble;
pub mod body;
pub mod candidate_options;
pub mod canonical;
pub mod capability;
pub mod declare;
pub mod error_codes;
pub mod hir;
pub mod imports;
pub mod instance_set;
pub mod limits;
pub mod lookup;
pub mod near_names;
pub mod octets;
pub mod program;
pub mod program_tables;
pub mod requires;
pub mod resolve;
pub mod selections;
pub mod signals;
mod struct_lines;
pub mod test_candidates;
pub mod type_facts;
pub mod types;

use hgl_diagnostics::{Category, Code, Diagnostic, Location};

use limits::{Limit, Limits};

pub use body::input::*;
pub use capability::Injectable;
pub use instance_set::{ConstInput, Instance, InstanceId, InstanceKey, InstanceSet, InstanceState};
pub use program::{
    Binding, CHANNEL_RESET, Decision, Declaration, DeclarationKind, DependentPack, ErrorCode,
    INTERFACE_PATH, Import, ImportKind, InterfaceKind, LocalKind, Module, ModuleFile, NameUse,
    OperatorRef, PartEquality, Phase, PreludeName, Program, REQUEST_TIMEOUT, Role, Test,
};
pub use program_tables::ConstInputFault;
pub use test_candidates::TestCandidateScope;
pub use types::{
    Argument, CallArguments, Constant, ConstantValue, DeclinedExpansion, Detail, EnumMember,
    EnumOf, EnumType, Field, FieldRef, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, InstantiationRequest, Member, MemberOf, NamedKind, NativeType, Pack,
    Parameter, ReflectedPack, Scalar, ScalarProperty, Signature, StructType, TraceStyle, Type,
    WrittenType,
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
///
/// This is the default. A check that counts the instances of one declaration
/// reads what the program has, [`Program::most_instances`]. The bounds of
/// `hgl_analyser` on other work, such as trials, passes, entries and walks over
/// several declarations, take this number until each has its row.
pub const INSTANCES: usize = Limits::DEFAULT.of(Limit::Instances);

/// The most a type may weigh once arguments stand for its parameters
/// (GEN-13). A type weighs one for itself and for each type inside it.
///
/// This is the default, and every check still reads it. What is passed over
/// here has to be what the analyser refuses, so they move together.
pub const WEIGHT: usize = Limits::DEFAULT.of(Limit::TypeWeight);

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
    /// GEN-39d: a called dispatch leaves a concrete struct uncovered.
    pub const IMPL_MISSING: &str = "impl.missing";
    /// A candidate declares a fixed parameter in its operator's pack slot (GEN-6).
    pub const IMPL_PACK: &str = "impl.pack";
    /// A candidate disagrees with a parameter in its operator's declaration (GEN-6).
    pub const IMPL_PARAMETER: &str = "impl.parameter";
    /// MESH-1, MESH-10: the result must carry the standard error.
    pub const MESH_RESULT: &str = "mesh.result";
    /// GEN-40: a warning. Structs that a mesh's key does not tell apart
    /// have candidates of their own.
    pub const MESH_KEY_STRUCT: &str = "mesh.key_struct";
    /// MESH-10: no mesh asks the called mesh in line, and it asks none.
    pub const MESH_NO_ASK: &str = "mesh.no_ask";
    /// GEN-39a: the selector must be the atomic of an abstract struct.
    pub const DISPATCH_SELECTOR: &str = "dispatch.selector";
    /// GEN-39g: a call on a round must select a part.
    pub const DISPATCH_RECURSIVE: &str = "dispatch.recursive";
    /// GEN-39b: only the dispatch itself may declare the default.
    pub const IMPL_DEFAULT: &str = "impl.default";
    /// GEN-39b: a dispatch takes temporal candidates only.
    pub const IMPL_ROLE: &str = "impl.role";
    /// A candidate's result disagrees with its operator's result for its parameters (GEN-6).
    pub const IMPL_RESULT: &str = "impl.result";
    /// A candidate's parameter types fall outside its operator's stated type set (GEN-6).
    pub const IMPL_REQUIRES: &str = "impl.requires";
    /// A native implementation completes no declaration (NATIVE-2).
    pub const NATIVE_MISSING_DECLARATION: &str = "native.missing_declaration";
    /// A native implementation's signature matches no native declaration
    /// of its name and role (NATIVE-2).
    pub const NATIVE_SIGNATURE: &str = "native.signature";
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
    /// A local hides a module, imported or prelude name (UNIT-12).
    pub const NAME_HIDES_DECLARATION: &str = "name.hides_declaration";
    /// `@suppress_warning` names no warning of the catalogue (ERR-10).
    pub const WARNING_UNKNOWN: &str = "warning.unknown";
    /// An expression statement without a call, an assignment or a `return`
    /// (ERR-10).
    pub const STATEMENT_NO_EFFECT: &str = "statement.no_effect";
    /// A generic type's name stands before a `<` that does not open its
    /// arguments (GEN-14).
    pub const GENERIC_INVALID_APPLICATION: &str = "generic.invalid_application";
    /// A pack parameter has a default (FN-8).
    pub const PACK_DEFAULT: &str = "pack.default";
    /// A pack parameter is marked `const` (FN-8).
    pub const PACK_CONST: &str = "pack.const";
    /// A fixed parameter follows a pack (FN-8).
    pub const PACK_ORDER: &str = "pack.order";
    /// `...{Name}` names no type pack of its declaration (FN-8), or an
    /// expansion's pattern names none (GEN-30).
    pub const PACK_UNDECLARED: &str = "pack.undeclared";
    /// A type pack's name among type arguments outside an expansion
    /// (GEN-28, proposed).
    pub const PACK_UNEXPANDED: &str = "pack.unexpanded";
    /// A second positional pack or a second named pack in one declaration (FN-8).
    pub const PACK_DUPLICATE: &str = "pack.duplicate";
    /// A native const implementation has a lifecycle hook (NATIVE-3).
    pub const NATIVE_CONST_HOOK: &str = "native.const_hook";
    /// A native const implementation has an `inject` (NATIVE-3).
    pub const NATIVE_CONST_INJECT: &str = "native.const_inject";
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
    /// function's parameter (TYPE-12), so that source has no place to keep a
    /// borrow past its call (core's LIFT-23).
    pub const ENDPOINT_POSITION: &str = "endpoint.position";
    /// A node's construct inside a block of a temporal function
    /// (TIME-3, TIME-5).
    pub const NODE_NESTED: &str = "node.nested";
    /// A node's construct in a `const fn` (FN-1, FN-2).
    pub const NODE_IN_VALUE_FUNCTION: &str = "node.in_value_function";
    /// A node's construct in an anonymous function of kind `fn`, whose
    /// body is composed where the graph is built (FN-7, FN-17a).
    pub const NODE_IN_COMPOSITION: &str = "node.in_composition";
    /// A `state`, `cache` or `inject` after a hook (TIME-5).
    pub const NODE_DECLARATION_ORDER: &str = "node.declaration_order";
    /// A second `start` or a second `stop` (TIME-5).
    pub const NODE_DUPLICATE_HOOK: &str = "node.duplicate_hook";
    /// A statement of a node's body that is no declaration and no hook
    /// (FN-2).
    pub const NODE_STATEMENT: &str = "node.statement";
    /// A node's construct or a `return` in a test (TST-3).
    pub const TEST_STATEMENT_PHASE: &str = "test.statement_phase";
    /// An `assert` outside a test's own statements (TST-3, TST-22). The
    /// catalogue row is proposed.
    pub const ASSERT_POSITION: &str = "assert.position";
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
    /// An inferred `var` declared with a trace (TST-3).
    pub const TRACE_VARIABLE: &str = "trace.variable";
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
    /// A read of what the node's own `out`, or a place in it, publishes in
    /// the cycle: its `delta_value`, `modified` or `removed_value` (TIME-9).
    pub const OUT_TICK_READ: &str = "out.tick_read";
    /// A write that gives `out` a value after `invalidate(out)` on every
    /// path to it (TIME-7).
    pub const OUT_WRITE_AFTER_INVALIDATE: &str = "out.write_after_invalidate";
    /// A temporal input read, or given to an endpoint operation, in
    /// `start`, or activated/passivated in `stop` (TIME-5).
    pub const INPUT_LIFECYCLE: &str = "input.lifecycle";
    /// A key of the global store that is the run's own (TIME-12).
    pub const STORE_RESERVED_KEY: &str = "store.reserved_key";
    /// A key of the global store used with two types in one program
    /// (TIME-12, core's CAP-6).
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
    /// A candidate of an operator, a dispatch or a mesh is declared in an
    /// application's file (UNIT-14, UNIT-16).
    pub const APPLICATION_IMPLEMENTATION: &str = "application.implementation";
    /// An application's file declares an operator, a dispatch or a mesh
    /// (UNIT-17).
    pub const APPLICATION_OPERATOR: &str = "application.operator";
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
    /// function and not `out` (TIME-9; core's LIFT-15: a value held is no
    /// endpoint to borrow).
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
    /// A constant position of a list's delta that is negative, past a
    /// fixed list's bounds, or in `updated` at or past the size a
    /// constant nonnegative `size_modified` of the same delta gives
    /// (TYPE-16).
    pub const DELTA_INDEX_BOUNDS: &str = "delta.index_bounds";
    /// TYPE-10, TYPE-16e, ERR-18: a constant change to a fixed list's size.
    pub const DELTA_SIZE_MISMATCH: &str = "delta.size_mismatch";
    /// `signal` somewhere other than the whole type of an input
    /// (TYPE-12).
    pub const SIGNAL_POSITION: &str = "signal.position";
    /// A generic type given the wrong number of arguments, or a
    /// type that takes none given some (GEN-2, GEN-13).
    pub const GENERIC_ARGUMENT_COUNT: &str = "generic.argument_count";
    /// A graph's loop is over a connection of a tuple, or over one whose
    /// members change while the program runs (CTRL-15). The catalogue row
    /// is proposed.
    pub const FOR_SEQUENCE: &str = "for.sequence";
    /// A list's size is not a nonnegative count (TYPE-10).
    pub const LIST_SIZE: &str = "list.size";
    /// A set's element or a dictionary's key is nullable (TYPE-14).
    pub const NULLABLE_KEY: &str = "nullable.key";
    /// A set's element or a dictionary's key is `f64` or holds `f64` at any
    /// depth (TYPE-1).
    pub const KEY_UNSTABLE: &str = "key.unstable";
    /// A key's abstract struct has a known descendant that holds `f64` (TYPE-1).
    pub const KEY_UNSTABLE_STRUCT: &str = "key.unstable_struct";
    /// TYPE-25: invalid key owner, repeated part or invalid field path.
    pub const KEY_FORM: &str = "key.form";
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
    /// A type or a value that a membership lists and every call rejects
    /// (GEN-16i).
    pub const REQUIRES_EXCLUDED: &str = "requires.excluded";
    /// A use whose options the requirement that states it does not name
    /// (GEN-16i).
    pub const REQUIRES_INCOMPLETE: &str = "requires.incomplete";
    /// A requirement that states no use in the body (GEN-16i).
    pub const REQUIRES_UNUSED: &str = "requires.unused";
    /// A test of a requirement that comes, with a negation on the way,
    /// to a candidate whose `requires` it is already testing with the
    /// same types (GEN-16). The catalogue's row is proposed.
    pub const REQUIRES_CYCLE: &str = "requires.cycle";

    /// A value's type is not the type its place requires (EXPR-5),
    /// or `null` stands where the type is not nullable (TYPE-14).
    pub const TYPE_MISMATCH: &str = "type.mismatch";
    /// A dictionary's fallback is not its exact value type (IDX-4).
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
    /// GEN-46: the comparison operands have no order.
    pub const OPERATOR_UNORDERED: &str = "operator.unordered";
    /// A call of an operator that two candidates admit equally (GEN-5:
    /// "tied most-specific candidates are ambiguous").
    pub const OPERATOR_AMBIGUOUS: &str = "operator.ambiguous";

    /// GEN-37 (proposed): a candidate of `getattr_` or `setattr_` for a type
    /// whose members are the language's own.
    pub const IMPL_MEMBER: &str = "impl.member";
    /// GEN-38 (proposed): a candidate of `getitem_` or `setitem_` for a type
    /// whose brackets are the language's own.
    pub const IMPL_INDEX: &str = "impl.index";
    /// GEN-6: a call can match two declared candidates equally.
    pub const OPERATOR_CANDIDATES_TIE: &str = "operator.candidates_tie";

    /// A parameter that may not be omitted follows one that may
    /// (UNIT-8).
    pub const DEFAULT_ORDER: &str = "default.order";
    /// A tuple's index is no constant, or is outside the tuple
    /// (EXPR-7).
    pub const TUPLE_INDEX: &str = "tuple.index";
    /// A slice whose step is a compile-time constant 0 (EXPR-35, condition 4).
    pub const SLICE_STEP: &str = "slice.step";
    /// A constant index is outside a fixed list or its atomic payload
    /// (EXPR-7, GEN-33).
    pub const LIST_INDEX: &str = "list.index";
    /// A value function that declares a result can reach its end with
    /// no value (FN-7).
    pub const RETURN_MISSING: &str = "return.missing";
    /// A `switch` label has the value of an earlier label (CTRL-6).
    pub const SWITCH_DUPLICATE_LABEL: &str = "switch.duplicate_label";
    /// A `return` takes a name as its value, with a label behind it on the
    /// same line (CTRL-6).
    pub const SWITCH_RETURN_VALUE: &str = "switch.return_value";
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

    /// A graph always calls itself, directly or through other graphs: no
    /// ordinary `if`, `switch` or loop decides a call on the way round
    /// (FN-3).
    pub const GRAPH_RECURSIVE: &str = "graph.recursive";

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

    /// Codes local to this compiler for implementation limits and
    /// rejections without a corresponding catalogue row.
    pub mod local {
        /// One type pack captures both positional and named parameters.
        pub const PACK_SHARED_CAPTURE: &str = "pack.shared_capture";
        /// A native graph requests a capability that belongs to a node.
        pub const NATIVE_INJECT_WITHOUT_WHEN: &str = "native.inject_without_when";

        /// Brackets admit a list and a set or a dictionary at an operator
        /// call. The compiler's own warning until brackets are always a list
        /// (EXPR-9, GEN-5g, #4062, #4064).
        pub const OPERATOR_SEQUENCE_READING: &str = "operator.sequence_reading";

        /// Brackets are read as a set or a dictionary, which braces write
        /// (EXPR-9). A warning until brackets are always a list (#4062, #4064).
        pub const SEQUENCE_BRACES_EXPECTED: &str = "sequence.braces_expected";

        /// `schemas` is supplied something other than one pack operand (GEN-10).
        pub const SCHEMAS_FORM: &str = "schemas.form";

        /// A term of a `requires` is written as a call of what is neither
        /// an operator nor a constraint predicate (GEN-3, GEN-16).
        pub const REQUIREMENT_CALLEE: &str = "requirement.callee";

        /// GEN-14 alternatives exceed the compiler's lowering allowance.
        pub const CHOICE_LIMIT: &str = "generic.choice_limit";

        /// The search for lengths of the type packs in a list of generic
        /// arguments stopped before it could tell whether the list fits
        /// (GEN-10).
        pub const LENGTH_LIMIT: &str = "generic.length_limit";

        /// An interface declared in a form its kind does not have
        /// (SVC-2, SVC-3, SVC-7, SVC-51).
        pub const INTERFACE_FORM: &str = "interface.form";

        /// The parameter of a `subscribe` or a `request` that is not one
        /// atomic argument with no `?` (SVC-42), or that of a `publish`
        /// written with a `signal` or a `?` (SVC-54).
        pub const INTERFACE_PARAMETER: &str = "interface.parameter";

        /// The `path` of a call that is no compile-time constant (SVC-3).
        pub const SERVICE_PATH: &str = "service.path";

        /// A `timeout` of zero or less (SVC-7).
        pub const SERVICE_TIMEOUT: &str = "service.timeout";

        /// Options given in braces after a name that is no service's, or
        /// a channel given to a parameter (SVC-3a).
        pub const SERVICE_REFERENCE: &str = "service.reference";

        /// An adaptor called, given to a parameter or read as a value
        /// (SVC-10).
        pub const ADAPTOR_USE: &str = "adaptor.use";

        /// A `serves` that names no interface, or one twice (SVC-10).
        pub const ADAPTOR_SERVES: &str = "adaptor.serves";

        /// Generic arguments of a `serves` that do not pair with the
        /// interface's parameters (SVC-35).
        pub const ADAPTOR_GENERICS: &str = "adaptor.generics";

        /// A binding of an adaptor that takes a name its `serves` is
        /// written with (SVC-43).
        pub const ADAPTOR_HIDES_SERVED: &str = "adaptor.hides_served";

        /// A `return` or a `yield` in an adaptor's body (SVC-10). A node-only
        /// construct there is `node.in_composition`.
        pub const ADAPTOR_BODY: &str = "adaptor.body";

        /// The output of a served interface assigned other than once, by
        /// `name = expression`, in the adaptor's body itself (SVC-10,
        /// SVC-38).
        pub const ADAPTOR_OUTPUT: &str = "adaptor.output";

        /// A member read through an interface that has none of that name
        /// there (SVC-10).
        pub const ADAPTOR_MEMBER: &str = "adaptor.member";

        /// The status of a channel assigned other than once, by
        /// `name.status = expression`, in the body itself of an adaptor
        /// that serves it (SVC-49).
        pub const ADAPTOR_STATUS: &str = "adaptor.status";

        /// The implementation of a native adaptor that lists other than
        /// the hooks its channel needs (SVC-30).
        pub const ADAPTOR_IMPLEMENTATION: &str = "adaptor.implementation";

        /// A type a channel does not carry (SVC-41).
        pub const CHANNEL_TYPE: &str = "channel.type";

        /// A channel called outside an adaptor's body, or twice in one
        /// (SVC-13, SVC-40).
        pub const CHANNEL_CALL: &str = "channel.call";

        /// A graph's loop over a range whose name is a constant in each pass
        /// (CTRL-16), of more passes than this compiler reads one by one.
        pub const RANGE_PASSES: &str = "range.passes";

        /// `burst` or `conflate` given what is no channel call with a
        /// result, or a `max_burst` that is no constant expression or not
        /// more than zero (SVC-16).
        pub const CHANNEL_RECEIVING: &str = "channel.receiving";

        /// A `bind` of what is no adaptor (SVC-11).
        pub const BIND_ADAPTOR: &str = "bind.adaptor";

        /// A bound on a queue that the adaptor has not, or that is not
        /// more than zero (SVC-20, SVC-44).
        pub const BIND_BOUND: &str = "bind.bound";

        /// A slice, `x[a:b:c]`, which this compiler does not read yet
        /// (EXPR-35, #2936): one of a connection (GEN-21h), and one that
        /// calls core's `slice` where the core a program holds declares none.
        pub const SLICE_UNSUPPORTED: &str = "slice.unsupported";

        /// Every local code of this stage.
        pub const ALL: [&str; 29] = [
            PACK_SHARED_CAPTURE,
            NATIVE_INJECT_WITHOUT_WHEN,
            OPERATOR_SEQUENCE_READING,
            SEQUENCE_BRACES_EXPECTED,
            SCHEMAS_FORM,
            REQUIREMENT_CALLEE,
            CHOICE_LIMIT,
            LENGTH_LIMIT,
            INTERFACE_FORM,
            INTERFACE_PARAMETER,
            SERVICE_PATH,
            SERVICE_TIMEOUT,
            SERVICE_REFERENCE,
            ADAPTOR_USE,
            ADAPTOR_SERVES,
            ADAPTOR_GENERICS,
            ADAPTOR_HIDES_SERVED,
            ADAPTOR_BODY,
            ADAPTOR_OUTPUT,
            ADAPTOR_MEMBER,
            ADAPTOR_STATUS,
            ADAPTOR_IMPLEMENTATION,
            CHANNEL_TYPE,
            CHANNEL_CALL,
            RANGE_PASSES,
            CHANNEL_RECEIVING,
            BIND_ADAPTOR,
            BIND_BOUND,
            SLICE_UNSUPPORTED,
        ];
    }
}

/// An error with a code of the specification's catalogue. It cites the
/// rule that requires it.
pub fn error(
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
pub fn local_error(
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
pub fn warning(
    category: Category,
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::warning(category, Code::Catalogued(code), at, message).with_rule(rule)
}

/// A warning of this compiler's own, which the specification's catalogue
/// does not list: `@suppress_warning` does not take it (ERR-10).
pub fn local_warning(
    category: Category,
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::warning(category, Code::Local(code), at, message).with_rule(rule)
}

/// Core's module as the pinned `hgl_core` declares it, built into the
/// compiler: each file's name for diagnostics, and its text.
///
/// UNIT-11: every module binds core's public declarations with no
/// `use`. Core is the part of the language every program has, so a
/// program is always analysed with core's module: its own where it
/// holds a `module core`, and this one where it does not. Whoever calls
/// `analyse` parses these files with the program's and passes them
/// along; the analyser reads only what it is given.
///
/// `include_str!` puts a file's text in the compiler when the compiler
/// is built, so the module is the one at the `spec/hgl_core` pin. A
/// test fails when the pin adds a file this list does not have.
pub const CORE_FILES: [(&str, &str); 27] = [
    (
        "<core>/core/calendar.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/calendar.hgl"),
    ),
    // OPS-14
    (
        "<core>/core/collection_order.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/collection_order.hgl"),
    ),
    (
        "<core>/core/collection_text.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/collection_text.hgl"),
    ),
    (
        "<core>/core/collections.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/collections.hgl"),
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
    // FILT-1 to FILT-6: ok_value, err_value and not_null.
    (
        "<core>/core/filters.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/filters.hgl"),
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
        "<core>/core/null_sink.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/null_sink.hgl"),
    ),
    // OPS-6 to OPS-8: ByteOrder, for an `i64` and its bytes.
    (
        "<core>/core/number_bytes.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/number_bytes.hgl"),
    ),
    // CSVC-4, CSVC-7: channel_status and response<Req, Resp>.
    (
        "<core>/core/services.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/services.hgl"),
    ),
    // IDX-10: slice and ClosedEnds.
    (
        "<core>/core/slices.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/slices.hgl"),
    ),
    // OPS-17
    (
        "<core>/core/windows.hgl",
        include_str!("../../../spec/hgl_core/hgl/core/windows.hgl"),
    ),
    (
        "<core>/native/capabilities.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/capabilities.hgl"),
    ),
    // COLL-1 to COLL-5: len, has and remove.
    (
        "<core>/native/collection_operations.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/collection_operations.hgl"),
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
    // CSVC-6, CSVC-23: the two opaque IDs and their conversions to str.
    (
        "<core>/native/services.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/services.hgl"),
    ),
    (
        "<core>/native/slices.hgl",
        include_str!("../../../spec/hgl_core/hgl/native/slices.hgl"),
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

/// A name that no declaration of some kinds takes, as a form of the language
/// has it ([`RESERVED_NAMES`]).
pub(crate) struct ReservedName {
    /// The name.
    pub(crate) name: &'static str,
    /// True for the kinds of declaration that may not take it.
    pub(crate) refuses: fn(DeclarationKind) -> bool,
    /// What the rejection says of the name it is given.
    pub(crate) message: fn(&str) -> String,
    /// The rule that reserves it.
    pub(crate) rule: &'static str,
}

/// The names reserved on declarations of some kinds (`name.reserved`). Those
/// of [`RESULT_FORMS`] are refused to every declaration, with a code of their
/// own.
pub(crate) const RESERVED_NAMES: [ReservedName; 3] = [
    ReservedName {
        name: "Type",
        refuses: |kind| {
            matches!(
                kind,
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
            )
        },
        message: |name| format!("the type name `{name}` is reserved for the descriptor type"),
        rule: "TYPE-18",
    },
    // UNIT-10, TYPE-18: a call written `type(x)` always queries a type.
    ReservedName {
        name: "type",
        refuses: |kind| {
            matches!(
                kind,
                DeclarationKind::Function(_)
                    | DeclarationKind::NativeFunction(_)
                    | DeclarationKind::Operator
            )
        },
        message: |name| format!("the name `{name}` is reserved for the type query `{name}(x)`"),
        rule: "UNIT-10",
    },
    ReservedName {
        name: hir::EndpointOperation::Scheduled.name(),
        refuses: |kind| kind.binding_role().is_some(),
        message: |name| {
            format!("the function name `{name}` is reserved for the activation form `{name}()`")
        },
        rule: "UNIT-10",
    },
];

/// The name of the view of a struct's field types, a form of the
/// language (GEN-10).
pub const FIELD_TYPES: &str = "field_types";

/// The names `inject` may name (TIME-8): "The injectables are `out`,
/// `logger`, `clock`, `scheduler`, `alarm`, `global_state`,
/// `run_config`, and `buffer_pool`; `inject` names no other."
///
/// A view of [`Injectable::ALL`].
pub const INJECTABLES: [&str; Injectable::ALL.len()] = {
    let mut names = [""; Injectable::ALL.len()];
    let mut index = 0;
    // A constant is worked out by the compiler, which runs no `for` there.
    while index < names.len() {
        names[index] = Injectable::ALL[index].name();
        index += 1;
    }
    names
};

/// The capability that is a run's own buffer pool (TIME-13).
pub const BUFFER_POOL: &str = "buffer_pool";

/// Core's function that makes a buffer pool, the one that gives a
/// `BufferPool` (TIME-13).
pub const MAKE_BUFFER_POOL: &str = "make_buffer_pool";

/// The capability that is a run's configuration (RUN-6): an
/// application's and an integration test's, and no function's, and the
/// one capability an `inject` gives a configuration in braces.
pub const RUN_CONFIG: &str = "run_config";
