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

use hgl_diagnostics::{Diagnostic, Diagnostics, Location, ReportId};
use hgl_source::{FileId, Span};

use crate::body::terms::Binder;
use crate::body::terms::{
    Aggregate, Head, Literal, Passing, Predicate, Primitive, TypeConstructor,
};
use crate::body::walk::{self, own};
use crate::body::{
    BodyStore, OwnerBody, OwnerId, OwnerRole, Policy, Slot, Term, TermKey, TokenSite, Use,
    WrittenForm,
};
use crate::constant::{Constants, holds_struct};
use crate::program::{Binding, DependentPack, Module, Program, Served};
use crate::substitution::named_arguments;
use crate::type_facts::names_parameter;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, DeltaInput, Detail, GenericParameter,
    InstantiationCheck, KeyTypeInput, StructType, Type, WrittenType,
};

use self::applications::OpenList;
use self::declarations::{Evidence, Kinds, declaration_kinds};

mod applications;
mod declarations;
mod forms;
pub(crate) mod lengths;
mod packs;
mod scan;
pub(crate) use applications::flat_struct_arity;
pub(crate) use scan::{
    call_entries, entry_location, generic_entries, generic_location, written_type_range,
};

/// What [`complete`] needs to know of every declaration before it reads the
/// types of any: made by [`index`], and not changed after.
///
/// The names, and the operator each candidate is for, are in the program
/// already: the import pass and resolution bound them.
pub(crate) struct Index {
    /// The kind of each generic parameter of every struct and callable, as
    /// far as the signatures settle it (GEN-13).
    kinds: Kinds,
}

/// Indexes the declarations of every module: numbers the enums' members,
/// and settles the kinds of generic parameters. Of [`Module::details`] only
/// the enums' are filled in, and no written type is recorded.
pub(crate) fn index(program: &mut Program, diagnostics: &mut Diagnostics) -> Index {
    // TYPE-7: an enum's members, each with its number, are read first:
    // a constant written in a type may name one, `Tagged<Mode(1)>`.
    crate::declared::number_enums(program, diagnostics);
    // A generic argument is read for the parameter it is given to, so
    // declared struct and callable kinds are settled first (GEN-13/14).
    let kinds = declaration_kinds(program, &program.body_tree);
    Index { kinds }
}

/// Reads the types of every module, filling in [`Module::details`] and
/// [`Module::written`]. Every declaration is in `indexed` by then, so a type
/// may name one of a later module.
pub(crate) fn complete(
    program: &mut Program,
    indexed: &Index,
    diagnostics: &mut Diagnostics,
) -> Left {
    let mut left = Left::default();
    // Clone the Arc to keep the store while the program changes.
    let tree = program.body_tree.clone();
    let store = &tree;
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        // The reader reads the whole program and so cannot change it.
        // What it finds is taken out when it is done, and written back.
        // A module is made from at least one file.
        let Some(mut reader) = Reader::new(program, store, module, &indexed.kinds, diagnostics)
        else {
            continue;
        };
        let mut details = Vec::with_capacity(module.declarations.len());
        let mut served = Vec::with_capacity(module.declarations.len());
        for (position, declaration) in module.declarations.iter().enumerate() {
            let detail = reader.declaration(declaration);
            served.push(std::mem::take(&mut reader.served));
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
        for bind in &module.binds {
            reader.enter(module.files[bind.file].file, bind.owner);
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
            constants,
            calls,
            field_name_arguments,
            dependent_packs,
            argument_typed,
            delta_inputs,
            key_type_inputs,
            ordinary_inputs,
            set_blocks,
            struct_applications,
            instantiation_checks,
            mut written,
            ..
        } = reader;

        left.ordinary_inputs.extend(ordinary_inputs);
        left.set_blocks.extend(set_blocks);
        program.argument_typed.extend(argument_typed);
        let module = &program.modules[index];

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
        module.served = served;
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
        module.folded_structs = constants.folded_structs.take();
        module.paired_default_names = paired_default_names;
    }
    normalize_read_pack_members(program, None);
    left
}

/// What [`complete`] leaves to later passes.
#[derive(Default)]
pub(crate) struct Left {
    /// Judged once inherited fields are known.
    pub(crate) ordinary_inputs: Vec<OrdinaryInput>,
    /// Judged once the bodies are typed.
    pub(crate) set_blocks: Vec<SetBlock>,
}

/// EXPR-9, CTRL-10: a block, `{a}`, refused as a generic argument where a set is
/// expected. Its report gets the hint of the comma where `{a,}` is a constant,
/// which a comparison in it says only once its candidate is selected (GEN-5).
pub(crate) struct SetBlock {
    /// The owner whose text holds the block.
    pub(crate) owner: OwnerId,
    /// The block, in `owner`.
    pub(crate) used: Use,
    /// The number of its report.
    pub(crate) report: ReportId,
    /// That report as it was told. An arm that CTRL-16 selects tells it again,
    /// by another number.
    pub(crate) told: Diagnostic,
    /// The CTRL-16 branch to which the report was deferred, if any.
    pub(crate) branch: Option<crate::body::Site>,
    /// What the report calls its place: `` `n` ``.
    pub(crate) place: String,
    /// The type of the set's members.
    pub(crate) member: Type,
    /// The generic value parameters in scope, each with its type.
    pub(crate) parameters: Vec<(Location, Type)>,
}

/// A named type written where an ordinary value is required (TYPE-12).
pub(crate) struct OrdinaryInput {
    pub(crate) owner: OwnerId,
    pub(crate) used: Use,
    pub(crate) at: Location,
    pub(crate) ty: Type,
    pub(crate) what: &'static str,
    pub(crate) rule: &'static str,
}

/// Canonicalizes written `Type::PackMember` keys once every declaration's
/// generic pack bounds and `keyed_by_name` flags have been read (GEN-10, GEN-17a).
/// On the second pass, revisit only packs whose bounds become exact
/// because a requirement rules out the empty pack. Report any change
/// to a struct's parents or fields so its members can be recomputed.
pub(crate) fn normalize_read_pack_members(
    program: &mut Program,
    requires_member: Option<fn(&Program, Location) -> bool>,
) -> bool {
    use crate::pack_types::{normalize_argument_pack_members, normalize_type_pack_members};
    use crate::types::GenericKind;

    let mut packs: HashMap<Location, (bool, Option<usize>)> = HashMap::new();
    for detail in program.modules.iter().flat_map(|module| &module.details) {
        let (generics, parameters) = match detail {
            Detail::Callable(signature) => (&signature.generics, &signature.parameters[..]),
            Detail::Struct(structure) => (&structure.generics, &[][..]),
            _ => continue,
        };
        for generic in generics {
            let GenericKind::Pack {
                mut minimum,
                mut maximum,
            } = generic.kind
            else {
                continue;
            };
            for parameter in parameters {
                if parameter.pack.is_some()
                    && matches!(parameter.ty, Type::Parameter { at, .. } if at == generic.at)
                {
                    minimum = minimum.max(parameter.pack_bounds.0);
                    maximum = maximum.into_iter().chain(parameter.pack_bounds.1).min();
                }
            }
            // GEN-10a: either the generic or an input can supply the upper bound.
            if let Some(nonempty) = requires_member {
                if minimum != 0 || maximum != Some(1) || !nonempty(program, generic.at) {
                    continue;
                }
                minimum = 1;
            }
            let fixed = (maximum == Some(minimum))
                .then(|| usize::try_from(minimum).ok())
                .flatten();
            packs.insert(generic.at, (generic.keyed_by_name, fixed));
        }
    }
    if packs.is_empty() {
        return false;
    }
    let mut struct_changed = false;
    let lookup = |at: Location| packs.get(&at).copied();
    for_each_published(program, &mut |published| match published {
        Published::Type(ty) => normalize_type_pack_members(ty, &lookup),
        Published::Layout(ty) => {
            let before = requires_member.is_some().then(|| ty.clone());
            normalize_type_pack_members(ty, &lookup);
            struct_changed |= before.is_some_and(|old| old != *ty);
        }
        Published::Argument(argument) => normalize_argument_pack_members(argument, &lookup),
    });
    struct_changed
}

/// A type or a generic argument that the declaration reader published.
enum Published<'t> {
    /// A written type, or one of a declaration's.
    Type(&'t mut Type),
    /// A struct's parent or the type of a field it declares, which its
    /// members are worked out from.
    Layout(&'t mut Type),
    /// An argument a call, a `serves` or an `instantiate` writes.
    Argument(&'t mut Argument),
}

/// Calls `visit` with each type and generic argument that the declaration
/// reader published, always in one order.
fn for_each_published(program: &mut Program, visit: &mut dyn FnMut(Published<'_>)) {
    use crate::types::GenericKind;

    fn generic_types(
        generics: &mut [crate::types::GenericParameter],
    ) -> impl Iterator<Item = &mut Type> {
        (generics.iter_mut()).filter_map(|generic| match &mut generic.kind {
            GenericKind::Value(ty) => Some(ty),
            _ => None,
        })
    }
    for module in &mut program.modules {
        for detail in &mut module.details {
            match detail {
                Detail::Constant(ty) => visit(Published::Type(ty)),
                Detail::Struct(read) => {
                    for ty in generic_types(&mut read.generics) {
                        visit(Published::Type(ty));
                    }
                    let fields = read.fields.iter_mut().filter_map(|field| field.ty.as_mut());
                    for ty in read.parents.iter_mut().chain(fields) {
                        visit(Published::Layout(ty));
                    }
                    for member in &mut read.members {
                        visit(Published::Type(&mut member.ty));
                    }
                    for version in &mut read.versions {
                        visit(Published::Type(&mut version.ty));
                    }
                }
                Detail::Callable(signature) => {
                    for ty in generic_types(&mut signature.generics) {
                        visit(Published::Type(ty));
                    }
                    for parameter in &mut signature.parameters {
                        visit(Published::Type(&mut parameter.ty));
                    }
                    if let Some(result) = &mut signature.result {
                        visit(Published::Type(result));
                    }
                }
                Detail::Native(native) => {
                    for property in &mut native.properties {
                        visit(Published::Type(&mut property.ty));
                    }
                }
                Detail::Enum(_) | Detail::Plain => {}
            }
        }
        for ty in module.annotation_types_mut() {
            visit(Published::Type(ty));
        }
        for input in &mut module.delta_inputs {
            visit(Published::Type(&mut input.payload));
        }
        for input in &mut module.key_type_inputs {
            visit(Published::Type(&mut input.ty));
        }
        for (_, written) in &mut module.struct_applications {
            visit(Published::Type(&mut written.ty));
        }
        for check in &mut module.instantiation_checks {
            for argument in &mut check.arguments {
                visit(Published::Argument(argument));
            }
        }
        for served_list in &mut module.served {
            for served in served_list {
                for (_, argument) in &mut served.arguments {
                    visit(Published::Argument(argument));
                }
            }
        }
        for argument in module.application_arguments_mut() {
            visit(Published::Argument(argument));
        }
    }
}

/// UNIT-13, TYPE-3: gives a struct constant that a written type holds by its
/// name, the `C` of `W<C>`, the value a call's argument has: its fields
/// ([`crate::constant::fold_struct_argument`]). The two spellings are then one
/// type. It runs once each struct's members are known, which an inherited
/// field needs. EXPR-9: a set member or dictionary key that folding makes the
/// same constant as an earlier entry is reported to `diagnostics` with both
/// entry origins. Returns whether a struct's parents or fields changed, so that
/// its members can be recomputed.
pub(crate) fn normalize_struct_arguments(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
) -> bool {
    // The structs with a generic value parameter that can take a struct. Most
    // programs, and core, have none.
    let takers: Takers = (program.modules.iter().enumerate())
        .flat_map(|(module, unit)| {
            (unit.details.iter().enumerate())
                .map(move |(declaration, detail)| ((module, declaration), detail))
        })
        .filter_map(|(id, detail)| match detail {
            Detail::Struct(read) if may_take_struct(read) => Some((id, read.clone())),
            _ => None,
        })
        .collect();
    if takers.is_empty() {
        return false;
    }
    let mut held = Vec::new();
    for_each_struct_argument(program, &takers, &mut |constant, slot| {
        held.push((constant.value.clone(), slot.clone()));
        false
    });
    let constants = Constants::default();
    let mut repeats = Vec::new();
    let mut read = (held.iter())
        .map(|(value, slot)| {
            let folded = crate::constant::fold_struct_argument(value, slot, program, &constants);
            if !folded.repeats.is_empty() {
                repeats.extend(folded.repeats);
                Some(ConstantValue::Unknown)
            } else {
                folded.value
            }
        })
        .collect::<Vec<_>>()
        .into_iter();
    for repeated in repeats {
        if !repeated.reported_in(diagnostics.as_slice(), repeated.again()) {
            diagnostics.emit(repeated.report_direct());
        }
    }
    // GEN-13: an instance tells the other slots, and takes the fields then.
    let mut names = Vec::new();
    for (value, _) in held.iter().filter(|(_, slot)| names_parameter(slot)) {
        crate::constant::held_names(value, &mut names);
    }
    let open = (names.into_iter())
        .filter_map(|value| {
            let mut value = value.clone();
            let ConstantValue::Named {
                module,
                declaration,
                alias,
                ..
            } = &mut value
            else {
                return None;
            };
            *alias = None;
            let id = (*module, *declaration);
            let Detail::Constant(own) = program.modules[id.0].details.get(id.1)? else {
                return None;
            };
            let folded = crate::constant::fold_struct_argument(&value, own, program, &constants);
            let fields = folded.value?;
            Some((id, (fields, folded.cost)))
        })
        .collect();
    program.struct_constants = Some(open);
    // The same order as above: each answer meets the argument it was read for.
    for_each_struct_argument(program, &takers, &mut |constant, _| {
        let Some(Some(value)) = read.next() else {
            return false;
        };
        constant.value = value;
        true
    })
}

/// The structs that can take a struct constant, as they were declared.
type Takers = HashMap<Id, StructType>;

/// Whether a generic value parameter of `read` is of a type that is or holds a
/// struct, `Pair`, `Pair?` or `list<Pair>`, or of one that its other arguments
/// tell: the `s` of `<T, const s: T>`.
fn may_take_struct(read: &StructType) -> bool {
    read.generics.iter().any(|generic| {
        matches!(&generic.kind, crate::types::GenericKind::Value(ty)
            if holds_struct(ty) || names_parameter(ty))
    })
}

/// Calls `visit` with each constant held by its name, or that holds one, that
/// an application of one of `takers` gives a parameter that takes a struct,
/// and that parameter's type with the application's arguments in place. One whose type still names a
/// parameter of the declaration around it is given too. The answer says
/// whether `visit` changed it. Returns whether a struct's layout changed.
fn for_each_struct_argument(
    program: &mut Program,
    takers: &Takers,
    visit: &mut dyn FnMut(&mut Constant, &Type) -> bool,
) -> bool {
    use crate::substitution::{TypePart, for_each_part};

    fn within(
        ty: &mut Type,
        takers: &Takers,
        visit: &mut dyn FnMut(&mut Constant, &Type) -> bool,
    ) -> bool {
        let mut changed = false;
        if let Type::Named {
            module,
            declaration,
            arguments,
            widths,
            ..
        } = ty
            && let Some(read) = takers.get(&(*module, *declaration))
        {
            for (place, slot) in named_arguments(read, arguments, widths.as_deref()) {
                if let Argument::Constant(constant) = &mut arguments[place]
                    && (holds_struct(&slot) || names_parameter(&slot))
                {
                    changed |= visit(constant, &slot);
                }
            }
        }
        for_each_part(ty, &mut |part| match part {
            TypePart::Type(inner) | TypePart::Key(inner) => changed |= within(inner, takers, visit),
            TypePart::Constant(constant) => {
                if let ConstantValue::Type(inner) = &mut constant.value {
                    changed |= within(inner, takers, visit);
                }
            }
        });
        changed
    }

    let mut layout_changed = false;
    for_each_published(program, &mut |published| match published {
        Published::Type(ty) => {
            within(ty, takers, visit);
        }
        Published::Layout(ty) => layout_changed |= within(ty, takers, visit),
        Published::Argument(argument) => {
            if let Argument::Type(ty) = argument {
                within(ty, takers, visit);
            }
        }
    });
    layout_changed
}

/// A declaration, by the position of its module in `Program::modules`
/// and its own in that module's `declarations`.
type Id = (usize, usize);

/// The note where a constraint names the parameter declared at `at`:
/// what it may read instead (GEN-3). One marked `const` is fixed only when
/// the graph is built (FN-1), and the note says how to test it.
pub(crate) fn parameter_note(body: &OwnerBody, at: Location) -> String {
    let reads = "a `requires` reads generic parameters and constants, and no other parameter";
    let constant = declarations::parameters(body)
        .filter(|(parameter, _)| parameter.passing == Passing::Const)
        .filter_map(|(parameter, _)| parameter.parameter_name())
        .find(|name| name.span.start == at.span.start);
    match constant {
        Some(name) => format!(
            "{reads}: to test `{name}`, declare it as a generic value parameter, \
             `<const {name}: ...>`, or check it in the body (GEN-3, FN-1)",
            name = name.text
        ),
        None => format!("{reads} (GEN-3)"),
    }
}

/// What the place a type is written in admits.
///
/// `#[derive(Clone, Copy)]` makes a `Position` a plain value, passed
/// about by copying, like an integer.
#[derive(Debug, Clone, Copy)]
struct Position {
    /// Set where only an ordinary value type may stand: what the place
    /// is, for the message, and the rule that says so.
    value: Option<(&'static str, &'static str)>,
    /// The struct's fields decide how this argument is used (TYPE-12).
    struct_argument: bool,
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
        struct_argument: false,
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
        struct_argument: false,
        signal: true,
        omissible: true,
        pack: true,
        constant: true,
        bare: true,
    };

    /// One type of a constraint: a single type with all required
    /// arguments supplied (GEN-2a, GEN-10d).
    const OPERAND: Position = Position {
        bare: false,
        pack: false,
        ..Position::OPEN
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
            struct_argument: self.struct_argument,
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
    /// The applications of the signature to judge once the kind of each of
    /// `generics` is settled (GEN-14).
    open_lists: Vec<OpenList>,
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
    /// Named types whose fields must be ordinary (TYPE-12).
    ordinary_inputs: Vec<OrdinaryInput>,
    /// Refused arguments that a comma may make a set (EXPR-9).
    set_blocks: Vec<SetBlock>,
    /// Written generic struct applications checked for unstable keys (TYPE-1).
    struct_applications: Vec<(crate::body::TermKey, WrittenType)>,
    /// `instantiate` requests checked for unstable keys (TYPE-1).
    instantiation_checks: Vec<InstantiationCheck>,
    /// What the `serves` of the adaptor being read names (SVC-10).
    served: Vec<Served>,
    /// Which function and exclusions each dependent pack names (FN-8).
    dependent_packs: HashMap<Location, DependentPack>,
    /// What [`Program::argument_typed`] gets from the module.
    argument_typed: HashSet<Location>,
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
    /// What was reported before each list of arguments being read whose
    /// reports are kept apart, the innermost last (ERR-9).
    set_aside: Vec<Diagnostics>,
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
            open_lists: Vec::new(),
            in_signature: false,
            expanding: Vec::new(),
            reading_struct: false,
            value_function: false,
            unsettled_target: false,
            read: HashMap::new(),
            written: Vec::new(),
            delta_inputs: Vec::new(),
            key_type_inputs: Vec::new(),
            ordinary_inputs: Vec::new(),
            set_blocks: Vec::new(),
            struct_applications: Vec::new(),
            instantiation_checks: Vec::new(),
            served: Vec::new(),
            dependent_packs: HashMap::new(),
            argument_typed: HashSet::new(),
            calls: Vec::new(),
            field_name_arguments: HashSet::new(),
            paired_default_names: HashMap::new(),
            constants: Constants::deferred(),
            diagnostics,
            set_aside: Vec::new(),
        })
    }
}

// ---- Reading the core ----

pub(crate) use crate::constant_terms::written_type;
use crate::constant_terms::{constant_type, default_of, missing, type_input, type_parts};
pub(crate) use crate::resolve::type_position;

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

/// [`crate::constant_terms::type_parts`] by slot, for a constructor of types that each take their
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

/// What a size evaluates as it is written: each term it reaches short of the
/// operand of a `type(e)`, which does not evaluate `e` (TYPE-18).
fn evaluated(body: &OwnerBody, size: Use) -> Vec<walk::Reached> {
    let query = |term: crate::body::TermId| {
        matches!(
            body.term(term),
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            }
        )
    };
    // The walk enters a root even when the stop predicate matches.
    let roots = Some(size).filter(|size| !query(size.term));
    walk::reached_short_of(body, roots, query)
}

/// UNIT-13: true where a size contains a written call or a callable
/// construction at any evaluated depth. A named constant may hold what
/// a call gives.
fn writes_call(body: &OwnerBody, size: Use) -> bool {
    evaluated(body, size).into_iter().any(|part| {
        // GEN-17: the synthetic domain call shares the membership's origin.
        matches!(
            body.term(part.term),
            Term::Apply {
                head: Head::Callable(_),
                ..
            }
        ) && body.origin(body.term_site(part.term)).form != WrittenForm::PackKeyMembership
    })
}

/// UNIT-13: the first `if` written in a size at any evaluated depth. A named
/// constant may hold what one gives. The body of a function that the size
/// only forms is not evaluated.
fn written_if(body: &OwnerBody, size: Use) -> Option<Use> {
    evaluated(body, size)
        .into_iter()
        .filter(|part| !part.in_lambda)
        .map(|part| Use {
            term: part.term,
            at: body.term_site(part.term),
        })
        .find(|used| {
            matches!(body.term(used.term), Term::Select { .. })
                && body.origin(used.at).form == WrittenForm::If
        })
}

/// UNIT-13: true where a size has a call or an `if` written in it, neither of
/// which a size admits.
pub(crate) fn no_size_form(body: &OwnerBody, size: Use) -> bool {
    writes_call(body, size) || written_if(body, size).is_some()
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
/// GEN-16g: a modifier before a requirement's argument supplies none.
fn direct_input(body: &OwnerBody, input: &crate::body::terms::Input) -> bool {
    input.at == input.value.at
        || input.role == crate::body::terms::Role::Generic
        || body.origin(input.at).form == WrittenForm::ConstraintArg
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
                        | Predicate::Cast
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
                // GEN-16h: a label does not change the operand position of
                // an option in a named operator requirement (GEN-10d, GEN-17).
                if matches!(input.role, Role::Configuration(_))
                    && by_term(parent.term) == Holds::PredicateCall
                {
                    Holds::PredicateCall
                } else if !direct_input(body, input) {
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
            Around::Input { parent, input } if direct_input(self.body(), input) => Some(parent),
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
