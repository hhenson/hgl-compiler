//! Reads the types written in a program.
//!
//! Every type the source writes is turned into a [`Type`]: the types of
//! parameters and results, of fields, of locals, and the type a
//! constructor names. What a type is made of is checked as it is read:
//!
//! * a name in a type position names a struct, an enum, a native type or
//!   a generic parameter that is a type;
//! * a generic type is given as many arguments as it declares (GEN-2);
//! * a set's element, a dictionary's key, a window's value, an atomic or
//!   result payload, and the type of constant configuration are ordinary
//!   value types (TYPE-12 and the grammar's `value_type`);
//! * `signal` stands only as the whole type of an input (TYPE-12), and
//!   `?` is not applied to `signal` (TYPE-14);
//! * a parameter and a result marked `ref` are recorded as marked: the
//!   mark is a mode, and no part of the type (TYPE-12, FN-16);
//! * a list's size is a count (TYPE-10), and a window's sizes are of one
//!   kind and in bounds (TYPE-11).
//!
//! Whether a value *has* the type its position asks for is not checked
//! here: no expression has a type yet.
//!
//! A type whose name nothing in the program binds is left for the prelude
//! (UNIT-11) and read as [`Type::Unknown`]; so is one already reported.
//! Nothing further is reported about an unknown type (ERR-9).
//!
//! The reader reads the body tree (`crate::body`, slice 4 of #1254): each
//! declaration's descriptor binders and roots, and the core terms under
//! them, in written order. Where a rule asks what holds a written type,
//! a parameter, a generic argument or an operand of a constraint, the
//! reader asks the owner's [`walk::Parents`]; where it asks how the type is
//! written, the type's origin. It reads no syntax tree.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::{FileId, Span};

use crate::body::terms::Binder;
use crate::body::terms::{Aggregate, Head, Literal, Predicate, Primitive, TypeConstructor};
use crate::body::walk::{self, own};
use crate::body::{
    BodyStore, OwnerBody, OwnerId, OwnerRole, Policy, Slot, Term, TermKey, TokenSite, Use,
    WrittenForm,
};
use crate::constant::Constants;
use crate::program::{Binding, DeclarationKind, DependentPack, Module, OperatorRef, Program};
use crate::types::{
    CallArguments, DeltaInput, Detail, GenericParameter, InstantiationCheck, KeyTypeInput, Type,
    WrittenType,
};

use self::declarations::{Evidence, Form, Kinds, declaration_kinds, generic_forms};

mod applications;
mod declarations;
mod forms;
mod packs;
mod scan;
pub(crate) use scan::{call_entries, generic_entries, written_type_range};

/// Reads the types of every module, filling in [`Module::details`] and
/// [`Module::written`].
pub(crate) fn read(program: &mut Program, diagnostics: &mut Diagnostics) {
    // TYPE-7: an enum's members, each with its number, are read first:
    // a constant written in a type may name one, `Tagged<Mode(1)>`.
    crate::declared::number_enums(program, diagnostics);
    // Clone the Arc to keep the store while the program changes.
    let tree = program.body_tree.clone();
    let store = &tree;
    // A generic argument is read for the parameter it is given to, so
    // declared struct and callable kinds are settled first (GEN-13/14).
    let kinds = declaration_kinds(program, store);
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        // The reader reads the whole program and so cannot change it.
        // What it finds is taken out when it is done, and written back.
        // A module is made from at least one file.
        let Some(mut reader) = Reader::new(program, store, module, &kinds, diagnostics) else {
            continue;
        };
        let mut details = Vec::with_capacity(module.declarations.len());
        for (position, declaration) in module.declarations.iter().enumerate() {
            let detail = reader.declaration(declaration);
            // An enum's members have been read already.
            details.push(match module.details.get(position) {
                Some(numbered @ Detail::Enum(_)) => numbered.clone(),
                _ => detail,
            });
        }
        // A test's statements: its block. Its declarations are owners
        // of their own, read as the module's.
        for test in &module.tests {
            reader.enter(module.files[test.file].file, test.owner);
            let block = reader.body().root(Slot::Body);
            reader.scan(block);
        }
        if let Some(run) = &module.run {
            reader.enter(module.files[run.file].file, run.owner);
            reader.scan(walk::roots(reader.body()).collect::<Vec<_>>());
        }
        for statement in &module.store {
            reader.enter(module.files[statement.file].file, statement.owner);
            reader.scan(walk::roots(reader.body()).collect::<Vec<_>>());
        }
        for (file, owner) in &module.instantiations {
            reader.enter(module.files[*file].file, *owner);
            reader.scan(walk::roots(reader.body()).collect::<Vec<_>>());
        }
        // Destructuring moves the completed buffers out of the reader,
        // ending its borrow of the program before publication.
        let Reader {
            paired_default_names,
            calls,
            field_name_arguments,
            dependent_packs,
            delta_inputs,
            key_type_inputs,
            struct_applications,
            instantiation_checks,
            mut written,
            ..
        } = reader;

        // File order, then source order.
        let position: HashMap<FileId, usize> = module
            .files
            .iter()
            .enumerate()
            .map(|(position, file)| (file.file, position))
            .collect();
        written.sort_by_key(|(_, written)| (position[&written.at.file], written.at.span.start));
        let module = &mut program.modules[index];
        module.details = details;
        module.dependent_packs = dependent_packs;
        let (keys, records) = written.into_iter().unzip();
        module.annotation_keys = keys;
        module.written = records;
        for (slot, &key) in module.annotation_keys.iter().enumerate() {
            module.annotation_slots.entry(key).or_insert(slot);
        }
        module.delta_inputs = delta_inputs;
        module.key_type_inputs = key_type_inputs;
        module.struct_applications = struct_applications;
        module.instantiation_checks = instantiation_checks;
        let (keys, records) = calls.into_iter().unzip();
        module.application_keys = keys;
        module.call_arguments = records;
        module.field_name_arguments = field_name_arguments;
        module.paired_default_names = paired_default_names;
    }
}

/// A declaration, by the position of its module in `Program::modules`
/// and its own in that module's `declarations`.
type Id = (usize, usize);

/// What the place a type is written in admits.
///
/// `#[derive(Clone, Copy)]` makes a `Position` a plain value, passed
/// about by copying, like an integer.
#[derive(Debug, Clone, Copy)]
struct Position {
    /// Set where only an ordinary value type may stand: what the place
    /// is, for the message, and the rule that says so.
    value: Option<(&'static str, &'static str)>,
    /// True where `signal` may stand.
    signal: bool,
    /// True where `?` may follow a type that is no ordinary value type:
    /// the whole type of an input, whose argument may then be omitted,
    /// or of a struct field, which is then optional (TYPE-14).
    omissible: bool,
    /// True where the name of a type pack may stand.
    pack: bool,
    /// True where the name of a generic value parameter may stand.
    constant: bool,
    /// True where a generic type may be named without its arguments.
    bare: bool,
}

impl Position {
    /// A result, a field, a parent, or a part of another type.
    const PLAIN: Position = Position {
        value: None,
        signal: false,
        omissible: false,
        pack: false,
        constant: false,
        bare: false,
    };

    /// The whole type of an input: `signal` may stand (TYPE-12), and so
    /// may `?` after a type that is no ordinary value type (TYPE-14).
    const INPUT: Position = Position {
        signal: true,
        omissible: true,
        ..Position::PLAIN
    };

    /// The whole type of a struct field: `?` may follow a type that is
    /// no ordinary value type, and the field is then optional (TYPE-14).
    const FIELD: Position = Position {
        omissible: true,
        ..Position::PLAIN
    };

    /// The type after `...` or inside `...{ }`: a type pack may be named
    /// (FN-8).
    const PACK: Position = Position {
        pack: true,
        ..Position::PLAIN
    };

    /// A generic argument: a type pack or a value parameter may be
    /// passed on by name.
    const ARGUMENT: Position = Position {
        pack: true,
        constant: true,
        ..Position::PLAIN
    };

    /// A place whose own rules are checked by a later pass: an operand
    /// of a constraint, an argument of an `instantiate`. Only what the
    /// type is made of is checked here.
    const OPEN: Position = Position {
        value: None,
        signal: true,
        omissible: true,
        pack: true,
        constant: true,
        bare: true,
    };

    /// A place for an ordinary value type only.
    fn value(what: &'static str, rule: &'static str) -> Position {
        Position {
            value: Some((what, rule)),
            ..Position::PLAIN
        }
    }

    /// The position of a part of a type written here: an element of a
    /// tuple or list, a dictionary's value. An ordinary value type is
    /// made of ordinary value types.
    fn part(self) -> Position {
        Position {
            value: self.value,
            ..Position::PLAIN
        }
    }
}

struct Reader<'a> {
    program: &'a Program,
    /// The program's body tree.
    store: &'a BodyStore,
    /// The module being read.
    module: &'a Module,
    /// The file being read.
    file: FileId,
    /// The owner being read: `enter` points the reader at one before it
    /// reads.
    owner: OwnerId,
    /// The kind of each generic parameter of every struct, as far as
    /// it is settled.
    kinds: &'a Kinds,
    /// The generic parameters of the declaration being read.
    generics: Vec<GenericParameter>,
    /// What the signature has said so far of each of `generics`.
    evidence: Vec<Evidence>,
    /// True while the signature of the declaration is read: its generic
    /// parameters, parameters, result, parents and fields. Only there
    /// does a use say what a generic parameter is (GEN-13).
    in_signature: bool,
    /// The type packs whose expansions' patterns are being read, the
    /// innermost last. Each is one type in its pattern (GEN-30).
    expanding: Vec<Location>,
    /// True while a struct is read.
    reading_struct: bool,
    /// True while a value function is read: a `const fn` or a native
    /// one (FN-1).
    value_function: bool,
    /// The operator a value candidate being read names (GEN-4). The
    /// candidate writes that operator's const options with no marker
    /// (GEN-6).
    option_owner: Option<OperatorRef>,
    /// True while a generic argument is read that is given to a
    /// parameter of a known struct whose kind is not settled.
    unsettled_target: bool,
    /// Types already read in this owner, including constructor heads.
    read: HashMap<crate::body::TermId, Type>,
    /// Every type read in the module so far.
    written: Vec<(crate::body::TermKey, WrittenType)>,
    /// Original operands of explicit delta applications (TYPE-16/18).
    delta_inputs: Vec<DeltaInput>,
    /// Written `set<E>` and `dict<K, V>` key positions (TYPE-1).
    key_type_inputs: Vec<KeyTypeInput>,
    /// Written generic struct applications checked for unstable keys (TYPE-1).
    struct_applications: Vec<(crate::body::TermKey, WrittenType)>,
    /// `instantiate` requests checked for unstable keys (TYPE-1).
    instantiation_checks: Vec<InstantiationCheck>,
    /// Which function and exclusions each dependent pack names (FN-8).
    dependent_packs: HashMap<Location, DependentPack>,
    /// The generic arguments of every call read in the module so far
    /// (GEN-8).
    calls: Vec<(crate::body::TermKey, CallArguments)>,
    /// Written call arguments whose constant value depends on a loop binding.
    field_name_arguments: HashSet<TermKey>,
    paired_default_names: HashMap<TermKey, crate::program::PairedDefaultName>,
    /// The values of the constants the module's types have named
    /// (UNIT-13).
    constants: Constants,
    diagnostics: &'a mut Diagnostics,
}

impl<'a> Reader<'a> {
    /// A reader for `module`; `None` for a module with no file, which
    /// has nothing to read.
    fn new(
        program: &'a Program,
        store: &'a BodyStore,
        module: &'a Module,
        kinds: &'a Kinds,
        diagnostics: &'a mut Diagnostics,
    ) -> Option<Reader<'a>> {
        let first = module.files.first()?;
        Some(Reader {
            program,
            store,
            module,
            file: first.file,
            owner: OwnerId(0),
            kinds,
            generics: Vec::new(),
            evidence: Vec::new(),
            in_signature: false,
            expanding: Vec::new(),
            reading_struct: false,
            value_function: false,
            option_owner: None,
            unsettled_target: false,
            read: HashMap::new(),
            written: Vec::new(),
            delta_inputs: Vec::new(),
            key_type_inputs: Vec::new(),
            struct_applications: Vec::new(),
            instantiation_checks: Vec::new(),
            dependent_packs: HashMap::new(),
            calls: Vec::new(),
            field_name_arguments: HashSet::new(),
            paired_default_names: HashMap::new(),
            constants: Constants::deferred(),
            diagnostics,
        })
    }
}

// ---- Reading the core ----

/// TYPE-1 to TYPE-3, GEN-3: use the slot or input mode for references.
/// FN-17 callable signatures and FN-19 packs have their own readers.
/// TYPE-10's unbounded operand is an extent even on a type edge.
pub(crate) fn type_position(body: &OwnerBody, used: Use) -> bool {
    use crate::body::terms::{NameKey, ReadMode};
    use walk::{Edge, Holder};
    let used = own(body, used);
    let holder = body.parents.holder(walk::outer_term(body, used.term));
    body.term_site(used.term) == used.at
        && match body.term(used.term) {
            Term::Ref(NameKey::Lexical(_)) => match holder {
                Some((Holder::Root(slot), _)) => matches!(
                    slot,
                    Slot::GenericType(_)
                        | Slot::ConfigType(_)
                        | Slot::ParamType(_)
                        | Slot::Result
                        | Slot::Base(_)
                        | Slot::MemberType(_)
                        | Slot::PropertyDomain(_)
                        | Slot::Type
                ),
                Some((Holder::Term { parent, edge }, _)) => match edge {
                    Edge::Annotation | Edge::ParamAnnotation(_) | Edge::Result => true,
                    Edge::Input(i) => {
                        matches!(body.term(parent.term), Term::Apply { inputs, .. } if inputs[i].mode == ReadMode::Type)
                    }
                    // GEN-10, ERR-9: a quantifier domain and recovery's
                    // surviving children have no input mode. A bare Ts can
                    // be written as a type or as a value on these edges.
                    Edge::Domain | Edge::Surviving(_) => {
                        body.origin(used.at).form == WrittenForm::NamedType
                    }
                    _ => false,
                },
                None => false,
            },
            // A builtin callee shares its construction's site (LEX-10).
            Term::Ref(NameKey::Builtin(_)) => !matches!(
                holder,
                Some((
                    Holder::Term {
                        edge: Edge::Callee,
                        ..
                    },
                    _
                ))
            ),
            Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                ..
            } => !matches!(
                constructor,
                TypeConstructor::Function(_) | TypeConstructor::Pack
            ),
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                inputs,
            } => inputs
                .first()
                .is_some_and(|callee| callee.mode == ReadMode::Type),
            _ => false,
        }
}

/// The type constructor at a direct occurrence, including under ERR-9 recovery.
fn constructor_of(body: &OwnerBody, used: Use) -> Option<TypeConstructor> {
    let used = own(body, used);
    match body.term(used.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Type(constructor)),
            ..
        } if body.term_site(used.term) == used.at => Some(*constructor),
        _ => None,
    }
}

/// ERR-9: true for a child the parser found missing: an empty gap at an
/// insertion site, where the parser's tree has no node. A missing child
/// is the parser's report and no term's meaning, so the reader tells it
/// by its origin.
fn missing(body: &OwnerBody, used: Use) -> bool {
    body.origin(used.at).form == WrittenForm::Missing
}

/// The parts written directly inside the type `used` is, in written
/// order: the operands of a type constructor. A function type's inputs
/// stand inside their own nodes, a pack member writes names, and a
/// named type's arguments stand in its argument list: none of those
/// has a part of its own.
pub(crate) fn type_parts(body: &OwnerBody, used: Use) -> Vec<Use> {
    let used = own(body, used);
    match body.term(used.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Type(constructor)),
            inputs,
        } if !matches!(
            constructor,
            TypeConstructor::Function(_) | TypeConstructor::PackMember
        ) =>
        {
            inputs
                .iter()
                .map(|input| input.value)
                .filter(|value| !missing(body, *value))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// [`type_parts`] by slot, for a constructor of types that each take their
/// own place (`dict<K, V>`): an operand the parser found missing, or
/// that is no type, is `None` in its slot, and the one after it keeps
/// its own. The builder gives the constructor one edge for each slot.
pub(crate) fn type_slots(body: &OwnerBody, used: Use) -> Vec<Option<Use>> {
    let used = own(body, used);
    match body.term(used.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Type(constructor)),
            inputs,
        } if !matches!(
            constructor,
            TypeConstructor::Function(_) | TypeConstructor::PackMember
        ) =>
        {
            inputs
                .iter()
                .map(|input| input.value)
                .map(|value| {
                    Some(value)
                        .filter(|value| !missing(body, *value) && type_position(body, *value))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The first part of the type `used` that is a type ([`type_parts`]).
pub(crate) fn type_input(body: &OwnerBody, used: Use) -> Option<Use> {
    type_parts(body, used)
        .into_iter()
        .find(|part| type_position(body, *part))
}

/// `used`, where it is written and is a type.
pub(crate) fn written_type(body: &OwnerBody, used: Option<Use>) -> Option<Use> {
    used.filter(|used| !missing(body, *used) && type_position(body, *used))
}

/// The written type of a constant's declaration: of its type and its
/// value, in written order, the first that is a type.
pub(crate) fn constant_type(body: &OwnerBody) -> Option<Use> {
    [body.root(Slot::Type), body.root(Slot::Value)]
        .into_iter()
        .find_map(|root| written_type(body, root))
}

/// The expression of a constant's declaration: of its type and its
/// value, in written order, the first that is not its written type.
pub(crate) fn constant_expression(body: &OwnerBody) -> Option<Use> {
    let written = constant_type(body);
    [body.root(Slot::Type), body.root(Slot::Value)]
        .into_iter()
        .flatten()
        .filter(|root| !missing(body, *root))
        .find(|root| Some(*root) != written)
}

/// The written default of a binder, when one is written after its `=`.
fn default_of(body: &OwnerBody, binder: &Binder) -> Option<Use> {
    binder.default.filter(|default| !missing(body, *default))
}

/// GEN-2: generic parameter defaults applied when a bare struct `NamedType`
/// omits `<...>`, if every generic parameter is a value parameter with a
/// default: the struct's file and owner, and each default's use there.
pub(crate) fn bare_struct_generic_defaults(
    program: &Program,
    module: usize,
    declaration: usize,
) -> Option<(FileId, OwnerId, Vec<Use>)> {
    let unit = program.modules.get(module)?;
    let declared = unit.declarations.get(declaration)?;
    if declared.kind != DeclarationKind::Struct {
        return None;
    }
    let owner = declared.owner?;
    let body = program.body_tree.owners.get(owner.index())?;
    let forms = generic_forms(body);
    if forms.is_empty() {
        return None;
    }
    let defaults = forms
        .into_iter()
        .map(|(parameter, _, form)| match form {
            Form::Value => default_of(body, parameter),
            Form::Plain | Form::Pack(..) => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((unit.files[declared.file].file, owner, defaults))
}

/// EXPR-9: an empty collection literal, optionally grouped in parentheses.
fn is_empty_collection(body: &OwnerBody, expression: Use) -> bool {
    let used = walk::ungrouped(body, expression);
    matches!(
        body.term(used.term),
        Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(Aggregate::Sequence | Aggregate::Braces)),
            inputs,
        } if inputs.is_empty()
    )
}

/// True when an expression is the literal `null`, in parentheses or
/// not: "Parentheses select grouping" (EXPR-1), so `(null)` is `null`.
fn is_null(body: &OwnerBody, expression: Use) -> bool {
    let used = walk::ungrouped(body, expression);
    matches!(body.term(used.term), Term::Atom(Literal::Null))
}

impl<'a> Reader<'a> {
    // ---- The owner being read ----

    /// The body of the owner being read.
    fn body(&self) -> &'a OwnerBody {
        self.store.owner(self.owner)
    }

    /// The body of the declaration `id`, when it has an owner.
    fn body_of(&self, (module, index): Id) -> Option<(OwnerId, &'a OwnerBody)> {
        let owner = self.program.modules[module].declarations[index].owner?;
        Some((owner, self.store.owner(owner)))
    }

    // ---- Reporting ----

    fn at(&self, span: Span) -> Location {
        Location::new(self.file, span)
    }

    /// The span of the node `used` was made at.
    fn span(&self, used: Use) -> Span {
        let body = self.body();
        body.origin(own(body, used).at).span
    }

    /// The location of the node `used` was made at.
    fn location(&self, used: Use) -> Location {
        self.at(self.span(used))
    }

    /// GEN-14: a lexical name or specialization in a type position
    /// can still resolve to a value parameter.
    fn named_type(&self, used: Use) -> bool {
        let body = self.body();
        let used = own(body, used);
        matches!(
            body.term(used.term),
            Term::Ref(crate::body::terms::NameKey::Lexical(_))
                | Term::Apply {
                    head: Head::Primitive(Primitive::Specialize),
                    ..
                }
        ) && type_position(body, used)
    }

    /// The written form of the node `used` was made at.
    fn form(&self, used: Use) -> WrittenForm {
        walk::form(self.body(), used)
    }

    /// The text of the node `used` was made at, a space where trivia
    /// stood ([`walk::text`]).
    fn text(&self, used: Use) -> String {
        walk::text(self.body(), used)
    }

    /// UNIT-10: the reference written here, including an application's callee.
    fn binding(&self, used: Use) -> Option<&'a Binding> {
        self.program.binding_of(self.owner, used)
    }

    /// The name the node `used` writes ([`walk::name`]).
    fn name_of(&self, used: Use) -> Option<&'a TokenSite> {
        walk::name(self.body(), used)
    }
}

/// True when the relation `relation` has a category among its operands,
/// `T in struct` (GEN-3).
fn has_category(body: &OwnerBody, relation: crate::body::TermId) -> bool {
    match body.term(relation) {
        Term::Apply { inputs, .. } => inputs.iter().any(|input| {
            matches!(
                body.term(input.value.term),
                Term::Atom(crate::body::terms::Literal::Category(_))
            )
        }),
        _ => false,
    }
}

/// The first operand written in the application `term`: its first
/// input the parser's tree holds a node for.
fn first_operand(body: &OwnerBody, term: crate::body::TermId) -> Option<Use> {
    match body.term(term) {
        Term::Apply { inputs, .. } => inputs
            .iter()
            .map(|input| input.value)
            .find(|value| !missing(body, *value)),
        _ => None,
    }
}

/// What holds a written type or operand, for the rules that ask (body-tree
/// design, rule 7): answered from the slot, edge, head or policy that
/// holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// Nothing holds it.
    Nothing,
    /// A parameter's type or default, a configuration parameter's too
    /// (FN-5, FN-18).
    Parameter,
    /// A generic parameter's type or default (GEN-1, GEN-13).
    GenericParameter,
    /// A result type: a declaration's, a function expression's, a
    /// function type's or a predicate call's (FN-7, FN-17, GEN-10).
    Result,
    /// A struct's base (TYPE-3).
    Bases,
    /// A struct field's type or value (TYPE-3, TYPE-4).
    Field,
    /// A native type's property (NATIVE-6).
    Property,
    /// A constant's type or value (UNIT-13).
    Constant,
    /// The domain of an operator's properties (GEN-9).
    OperatorProperties,
    /// The generic arguments of a call, a construction or a
    /// specialization (GEN-8).
    GenericArguments,
    /// The type of a `let`, `var`, `state` or `cache` (TYPE-12).
    Local,
    /// The type or default of a function expression's parameter (FN-14).
    LambdaParameter,
    /// An operand of a requirement's `==`, `!=`, `in` or `is` (GEN-3).
    Relation,
    /// A member of a requirement's `{…}` set (GEN-3).
    Set,
    /// The element of a pack's braces (FN-8).
    Pack,
    /// An operand of a requirement's predicate call (GEN-10).
    PredicateCall,
    /// Anything else.
    Other,
}

/// GEN-10: an expansion is written on a generic input, but its type
/// belongs directly to the enclosing tuple or application. Other
/// wrappers, such as a function parameter, supply their own context.
fn direct_input(input: &crate::body::terms::Input) -> bool {
    input.at == input.value.at || input.role == crate::body::terms::Role::Generic
}

/// What holds a written node, as the parser's tree had it.
#[derive(Debug, Clone, Copy)]
enum Around<'b> {
    /// It is the root of a slot: the declaration's part that slot
    /// names holds it, a parameter, a generic parameter, a field.
    Root(Slot),
    /// It is an input of an application.
    Input {
        /// The application.
        parent: Use,
        /// The input.
        input: &'b crate::body::terms::Input,
    },
    /// It is another edge of a term.
    Edge {
        /// The term.
        parent: Use,
        /// The edge.
        edge: crate::body::walk::Edge,
    },
    /// It stands in a wrapper of the same term, `(e)`.
    Wrapper,
    /// Nothing holds it.
    Nothing,
}

impl<'a> Reader<'a> {
    /// What holds the node `used` was made at. Of a `Recovered` gap,
    /// what holds the gap: the node it stands for is its first child.
    fn around(&self, used: Use) -> Around<'a> {
        let body = self.body();
        let Some((holder, held_at)) = body.parents.holder(used.term) else {
            return Around::Nothing;
        };
        // The use the holder holds: the node itself, or a wrapper around
        // it, `(e)`, whose innermost wrapper is the node's parent.
        if held_at != used.at {
            let mut wrapper = held_at;
            // A wrapper's chain ends: each step goes inward.
            for _ in 0..body.origins.len() {
                match body.origin(wrapper).wrapped {
                    Some(inner) if inner == used.at => return Around::Wrapper,
                    Some(inner) => wrapper = inner,
                    None => break,
                }
            }
        }
        match holder {
            walk::Holder::Root(slot) => Around::Root(slot),
            walk::Holder::Term {
                parent,
                edge: walk::Edge::Input(index),
            } => match body.term(parent.term) {
                Term::Apply { inputs, .. } => match inputs.get(index) {
                    Some(input) => Around::Input { parent, input },
                    None => Around::Nothing,
                },
                _ => Around::Nothing,
            },
            walk::Holder::Term { parent, edge } => Around::Edge { parent, edge },
        }
    }

    /// What holds the node `used` was made at, read from the slot, the
    /// edge or the term that holds it, and not from how the holder was
    /// written (body-tree design, rule 7). A node nothing holds is
    /// [`Holds::Nothing`].
    fn holds(&self, used: Use) -> Holds {
        let body = self.body();
        // What a term is as a holder: the head of an application, or the
        // storage policy of a binding.
        let by_term = |term: crate::body::TermId| match body.term(term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
                ..
            } => Holds::PredicateCall,
            Term::Apply {
                head:
                    Head::Primitive(Primitive::Predicate(
                        Predicate::Membership
                        | Predicate::Is
                        | Predicate::Equal
                        | Predicate::NotEqual,
                    )),
                ..
            } => Holds::Relation,
            // GEN-3 judges a constraint's `{…}` domain as written: an
            // ordinary set literal lowers to the same braces, and its
            // members are values, not types.
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                ..
            } if body.origin(body.term_site(term)).form == WrittenForm::ConstraintSet => Holds::Set,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
                ..
            } => Holds::Pack,
            Term::Bind { binder }
                if matches!(
                    binder.policy,
                    Policy::Let | Policy::Var | Policy::State | Policy::Cache
                ) =>
            {
                Holds::Local
            }
            _ => Holds::Other,
        };
        match self.around(used) {
            Around::Nothing => Holds::Nothing,
            // `(e)`: a wrapper holds no rule's operand.
            Around::Wrapper => Holds::Other,
            Around::Root(slot) => match slot {
                Slot::GenericType(_) | Slot::GenericDefault(_) => Holds::GenericParameter,
                Slot::ConfigType(_)
                | Slot::ConfigDefault(_)
                | Slot::ParamType(_)
                | Slot::ParamDefault(_) => Holds::Parameter,
                Slot::Result => Holds::Result,
                Slot::Requires => Holds::Other,
                Slot::Base(_) => Holds::Bases,
                Slot::MemberType(index) | Slot::MemberValue(index) => {
                    match body.declaration.members.get(index as usize) {
                        Some(member) => match member.policy {
                            Policy::Field | Policy::Override => Holds::Field,
                            Policy::Property => Holds::Property,
                            _ => Holds::Other,
                        },
                        None => self.owner_holds(),
                    }
                }
                Slot::PropertyDomain(_) => Holds::OperatorProperties,
                _ => self.owner_holds(),
            },
            Around::Input { parent, input } => {
                use crate::body::terms::{Operand, Role};
                if !direct_input(input) {
                    // An input with a node of its own: a function type's
                    // `-> T` holds its result; the others (an argument, a
                    // parameter) hold no rule's operand.
                    if input.role == Role::Operand(Operand::Result) {
                        Holds::Result
                    } else {
                        Holds::Other
                    }
                } else {
                    match (body.term(parent.term), &input.role) {
                        (
                            Term::Apply {
                                head:
                                    Head::Primitive(Primitive::Specialize | Primitive::Instantiate)
                                    | Head::Callable(_),
                                ..
                            },
                            Role::Generic,
                        ) => Holds::GenericArguments,
                        (
                            Term::Apply {
                                head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
                                ..
                            },
                            Role::Operand(Operand::Result),
                        ) => Holds::Result,
                        _ => by_term(parent.term),
                    }
                }
            }
            Around::Edge { parent, edge } => match (body.term(parent.term), edge) {
                (Term::Lambda { .. }, walk::Edge::Result) => Holds::Result,
                (
                    Term::Lambda { params, .. },
                    walk::Edge::ParamAnnotation(index) | walk::Edge::ParamDefault(index),
                ) => {
                    if params.get(index).is_some() {
                        Holds::LambdaParameter
                    } else {
                        by_term(parent.term)
                    }
                }
                (Term::Gap { surviving }, walk::Edge::Surviving(index))
                    if walk::is_recovered(body, parent.term) =>
                {
                    // The node a recovered gap stands for is its first
                    // child; the rest are that node's own children.
                    // A gap with no node of its own stands for a binder
                    // or an owner: its children are held as it is.
                    let wrapped = body.origin(body.term_site(parent.term)).wrapped;
                    match (index, wrapped, surviving.first()) {
                        (0, _, _) | (_, None, _) | (_, _, None) => self.holds(parent),
                        // A node's own term holds them.
                        (_, Some(_), Some(node)) if node.at == body.term_site(node.term) => {
                            by_term(node.term)
                        }
                        _ => Holds::Other,
                    }
                }
                _ => by_term(parent.term),
            },
        }
    }

    /// What a root with no slot of its own is held by: the declaration
    /// it belongs to (UNIT-13: a constant's type).
    fn owner_holds(&self) -> Holds {
        if self.body().declaration.role == OwnerRole::Constant {
            Holds::Constant
        } else {
            Holds::Other
        }
    }

    /// The use of the term around the node `used` was made at, where a
    /// term's node holds it directly: the application whose operand it
    /// is, the relation it is compared in.
    fn parent_use(&self, used: Use) -> Option<Use> {
        match self.around(used) {
            Around::Input { parent, input } if direct_input(input) => Some(parent),
            Around::Edge { parent, .. } => Some(parent),
            _ => None,
        }
    }

    /// The declaration's parameter whose written type `used` is: its
    /// binder.
    fn parameter_of(&self, used: Use) -> Option<&'a Binder> {
        let body = self.body();
        match self.around(used) {
            Around::Root(Slot::ParamType(index)) => body.declaration.parameters.get(index as usize),
            Around::Root(Slot::ConfigType(index)) => {
                body.declaration.configuration.get(index as usize)
            }
            _ => None,
        }
    }
}
