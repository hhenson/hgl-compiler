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
//! * `trace_order` checks constant keys in typed test traces (TST-7);
//! * `store_keys` rejects a key of the global store used with two
//!   types in one program, read from the typed program (TIME-12).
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
//! in [`Module::prelude_names`]. [`CoreBase`] holds core's files parsed, for
//! every program of a process, and a [`Kept`] holds core resolved, for every
//! program its owner analyses.
//!
//! # Like every stage
//!
//! [`analyse`] reads the parser's output and the diagnostics sink and
//! nothing else, reports every problem it finds, and gives a program for
//! any input: a declaration the parser could not read whole is left out
//! and the rest is analysed.

// Layers 1 to 4, a crate of their own. Its modules keep their paths here.
pub use hgl_program::body::input::*;
pub use hgl_program::program::{DispatchTable, DispatchTarget};
pub use hgl_program::type_facts::held_value;
pub use hgl_program::{
    Argument, BUFFER_POOL, Binding, CHANNEL_RESET, CORE_FILES, CallArguments, ConstInput,
    ConstInputFault, Constant, ConstantValue, Decision, Declaration, DeclarationKind,
    DeclinedExpansion, DependentPack, Detail, EnumMember, EnumOf, EnumType, ErrorCode, Field,
    FieldRef, FunctionParameter, FunctionType, GenericKind, GenericParameter, INJECTABLES,
    INSTANCES, INTEGRATION_LIMIT, INTERFACE_PATH, Import, ImportKind, Injectable, Instance,
    InstanceId, InstanceKey, InstanceSet, InstanceState, InstantiationRequest, InterfaceKind,
    LocalKind, MAKE_BUFFER_POOL, Member, MemberOf, Module, ModuleFile, NameUse, NamedKind,
    NativeType, OperatorRef, Pack, Parameter, PartEquality, Phase, PreludeName, Program,
    REQUEST_TIMEOUT, RESULT_FORMS, RUN_CONFIG, ReflectedPack, Role, Scalar, ScalarProperty,
    Signature, StructType, Test, TestCandidateScope, TraceStyle, Type, WrittenType, canonical,
    codes, hir, instance_set, limits, octets, requires, selections,
};
use hgl_program::{
    FIELD_TYPES, assemble, body, candidate_options, declare, error, error_codes, imports,
    local_error, local_warning, near_names, program, program_tables, resolve, signals,
    test_candidates, type_facts, types, warning,
};

mod bindings;
#[cfg(test)]
mod boundary;
mod brackets;
pub mod call_inputs;
mod channel_sites;
mod channels;
mod const_inputs;
mod constant;
mod constant_scalars;
mod constant_terms;
mod constant_values;
pub mod core_base;
mod cycles;
mod declared;
pub mod denied;
mod documentation;
mod expected_calls;
pub mod formatting;
mod forms;
mod instance;
mod key_types;
mod known_constants;
pub use instance::InstanceInputs;
pub use known_constants::is_private_collection_length;
pub use monomorphise::{CallableLimit, CallableLimits, Monomorphised, monomorphise};
mod laws;
mod layout_applications;
mod layout_queries;
pub mod monomorphise;
pub mod obligations;
pub mod open_calls;
mod ordinary;
pub mod pack_slots;
mod pack_types;
mod phases;
mod pipeline;
mod pools;
mod read;
mod rejection_cases;
mod relation;
mod service_instances;
mod services;
mod signatures;
mod store_keys;
mod substitution;
pub use layout_applications::LayoutApplications;
#[cfg(test)]
mod tests;
mod trace_order;
mod type_parts;
mod type_values;
mod typed_constants;
pub use type_values::TypeStorageLimit;
mod typed_dump;
pub use pipeline::{
    Kept, RejectionChecks, analyse, analyse_every_call, analyse_for_rejections, analyse_open_calls,
    analyse_production, analyse_with, analyse_with_selections,
};
/// Test instrumentation: the typed program as text for `diff -u` (#1437).
pub use typed_dump::{dump_owner, dump_payload, dump_typed_bodies};
mod values;
mod warnings;
pub mod written;
mod written_use;

// What later stages ask of a type of `hgl_program`, by trait: a method of its own
// can only be written in its own crate.
pub use channel_sites::ChannelSiteChecks;
pub use const_inputs::ConstInputs;
pub use constant::ConstantTypes;
pub use core_base::CoreBase;
pub use instance::{DefaultInputs, InstanceDefaults};
pub use layout_queries::LayoutChecks;
pub use obligations::Obligations;
pub use service_instances::ServiceInstances;
pub use service_instances::{AdaptorChannel, ServedInstance, adaptor_channel};
pub use store_keys::StoreKeys;
pub use substitution::substitute_within;
pub use type_values::TypeValues;
pub use values::dispatch::{
    DispatchArm, DispatchChoice, DispatchRound, dispatch_caller, dispatch_choices, dispatch_round,
    dispatch_selector,
};
pub use values::part_equalities::{EqualityLookup, EqualityPath};
pub use values::part_orders::{PartOrder, PartOrdering, compared_parent};
pub use values::{
    ConfigurationDefaults, EndpointShapes, FieldDefaultInstances, InterfaceReads, PartEqualities,
};
pub use values::{
    dispatch_signature, entry_name, held_type, infer_struct_from_parent, interface_signature,
    interface_value, native_signature, omission_removed, response_reply,
};
