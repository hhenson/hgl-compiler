//! Reads declarations and settles generic parameter kinds.

use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::{FileId, Span};

use crate::body::terms::{
    Aggregate, Binder, CoreName, Head, Literal, NameKey, Operand, Passing, Phase, Policy,
    Predicate, Primitive, Role, Term, TypeConstructor,
};
use crate::body::walk;
pub(super) use crate::body::walk::cardinality;
use crate::body::{
    BodyStore, OwnerBody, OwnerId, OwnerRole, Slot, TermId, TokenSite, Use, WrittenForm,
};
pub(super) use crate::constant_terms::{Form, generic_forms};
use crate::declared::{names_one_of, same_type};
use crate::program::{
    Binding, CHANNEL_RESET, Declaration, DeclarationKind, INTERFACE_PATH, InterfaceKind, LocalKind,
    Program, Role as BindingRole, Served,
};
use crate::type_facts::plain_value_type;
use crate::types::{
    Detail, Field, FunctionParameter, FunctionType, GenericKind, GenericParameter, Pack, Parameter,
    Scalar, Signature, StructType, Type,
};
use crate::{codes, error};

use super::lengths::Tries;
use super::{
    Id, Position, Reader, default_of, is_empty_collection, is_null, missing, type_input,
    written_type,
};

/// What a generic parameter is, as far as is known (GEN-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A type.
    Type,
    /// A compile-time value.
    Value,
    /// A type pack.
    Pack,
    /// Not settled.
    Unknown,
}

impl Kind {
    pub(super) fn of(kind: &GenericKind) -> Kind {
        match kind {
            GenericKind::Plain => Kind::Unknown,
            GenericKind::Type => Kind::Type,
            GenericKind::Pack { .. } => Kind::Pack,
            GenericKind::Value(_) => Kind::Value,
        }
    }
}

/// The declared kind of each generic parameter of a struct or callable.
pub(super) type Kinds = HashMap<Id, Vec<Kind>>;

/// Settles the declared generic kinds of structs and callables.
///
/// A parameter written plain, `T`, is a type or a value by how the
/// struct's parents and fields use it (GEN-13). One use is as an
/// argument of another struct, `Grid<N>`, which says what `N` is only
/// when the kind of `Grid`'s parameter is known. So the structs are read
/// again and again, each time with what the time before settled, until a
/// reading settles nothing more. Callable signatures participate so GEN-14
/// can choose the contextual Type spelling before a body is read.
/// What these readings report is thrown
/// away: `complete` reports it once, reading with every kind known.
pub(super) fn declaration_kinds(program: &Program, store: &BodyStore) -> Kinds {
    let mut kinds = Kinds::new();
    for (module, declared) in program.modules.iter().enumerate() {
        for (index, declaration) in declared.declarations.iter().enumerate() {
            if declaration.kind == DeclarationKind::Struct
                || declaration.kind == DeclarationKind::Operator
                || declaration.kind.role().is_some()
                || declaration.kind.is_adaptor()
                || declaration.kind == DeclarationKind::NativeAdaptorImplementation
            {
                let Some(owner) = declaration.owner else {
                    continue;
                };
                let written = generic_forms(store.owner(owner))
                    .iter()
                    .map(|(_, _, form)| match form {
                        Form::Plain => Kind::Unknown,
                        Form::Pack(..) => Kind::Pack,
                        Form::Value => Kind::Value,
                    })
                    .collect();
                kinds.insert((module, index), written);
            }
        }
    }
    loop {
        // What this reading settles: a declaration's parameter position
        // and its kind.
        let mut settled: Vec<(Id, usize, Kind)> = Vec::new();
        for (module, declared) in program.modules.iter().enumerate() {
            let mut unheard = Diagnostics::new();
            let Some(mut reader) = Reader::new(program, store, declared, &kinds, &mut unheard)
            else {
                continue;
            };
            for (index, declaration) in declared.declarations.iter().enumerate() {
                let id = (module, index);
                let open = kinds
                    .get(&id)
                    .is_some_and(|known| known.contains(&Kind::Unknown));
                if !open {
                    continue;
                }
                // GEN-13: only the signature and stated constraints settle
                // a callable's kind. Its body cannot change that contract.
                if declaration.kind == DeclarationKind::Struct {
                    reader.declaration(declaration);
                } else {
                    reader.declaration_signature(declaration);
                }
                for (position, generic) in reader.generics.iter().enumerate() {
                    let now = Kind::of(&generic.kind);
                    // A kind once settled stays, so the readings end.
                    if kinds[&id].get(position) == Some(&Kind::Unknown) && now != Kind::Unknown {
                        settled.push((id, position, now));
                    }
                }
            }
        }
        if settled.is_empty() {
            return kinds;
        }
        for (id, position, kind) in settled {
            if let Some(known) = kinds.get_mut(&id) {
                known[position] = kind;
            }
        }
    }
}

/// What the signature of a declaration says of one of its plain generic
/// parameters (GEN-13).
#[derive(Debug, Clone, Default)]
pub(super) struct Evidence {
    /// Where it is first used as a type.
    as_type: Option<Location>,
    /// Where it is first used as a value.
    as_value: Option<Location>,
    /// The value cannot itself be a type (TYPE-18), so a comparison
    /// with it also makes the other operand a value.
    non_type_value: bool,
    /// Where it is compared, when only the name of a constant says that it
    /// is no type, one it is compared with or that is behind another
    /// parameter. Where it is a type, the fault is reported at that name
    /// (UNIT-10), and so `as_value` does not have it.
    by_constant: Option<Location>,
    /// True when something this pass does not read may yet say what
    /// it is: another constraint uses it, or it is given to a type whose
    /// declaration is not known.
    open: bool,
    /// True when it is given to a generic parameter of a struct whose
    /// own kind nothing settles. That says nothing of what it is.
    dependent: bool,
}

/// GEN-13a: a comparison can carry a kind from a fixed operand or
/// another plain parameter. Keep the latter's index for later readings.
#[derive(Clone, Copy)]
enum Compared {
    Fixed(Kind),
    /// The name of a constant that holds no type. Compared with a type, it
    /// is reported there (`type.not_a_type`).
    Constant,
    Parameter(usize, Location),
}

impl Compared {
    fn kind(self, evidence: &[Evidence]) -> Kind {
        match self {
            Self::Fixed(kind) => kind,
            Self::Constant => Kind::Value,
            Self::Parameter(index, _) if evidence[index].as_type.is_some() => Kind::Type,
            Self::Parameter(index, _) if evidence[index].non_type_value => Kind::Value,
            _ => Kind::Unknown,
        }
    }

    /// True for a parameter that something not read here may yet tell. One
    /// whose kind is settled has no more to tell of what it stands with.
    fn may_be_told(self, evidence: &[Evidence]) -> bool {
        matches!(self, Self::Parameter(index, _) if evidence[index].open)
            && self.kind(evidence) == Kind::Unknown
    }

    /// Leaves a parameter open; true when it was not.
    fn leave_open(self, evidence: &mut [Evidence]) -> bool {
        let Self::Parameter(index, _) = self else {
            return false;
        };
        !std::mem::replace(&mut evidence[index].open, true)
    }

    /// True for a value that is one by more than a constant's name: a
    /// literal, or a parameter which a literal, a size or a use makes one.
    fn is_own_evidence(self, evidence: &[Evidence]) -> bool {
        match self {
            Self::Fixed(kind) => kind == Kind::Value,
            Self::Constant => false,
            Self::Parameter(index, _) => {
                self.kind(evidence) == Kind::Value && evidence[index].by_constant.is_none()
            }
        }
    }

    /// Record new evidence once. A Type value may compare with a type
    /// without itself becoming a type parameter (TYPE-18). `from` is what
    /// it is compared with: one that makes a value [of its own
    /// accord](Self::is_own_evidence) is evidence that a constant's name
    /// beside it is not (`by_constant`), whichever is read first.
    fn infer(self, kind: Kind, from: &[Self], evidence: &mut [Evidence]) -> bool {
        let Self::Parameter(index, used) = self else {
            return false;
        };
        let own_evidence = from.iter().any(|other| other.is_own_evidence(evidence));
        let said = &mut evidence[index];
        match kind {
            Kind::Type
                if said.as_type.is_none() && (said.as_value.is_none() || said.non_type_value) =>
            {
                said.as_type = Some(used);
            }
            Kind::Value if !said.non_type_value => {
                let conflicts = said.as_type.is_some() && said.as_value.is_some();
                if conflicts || own_evidence {
                    said.as_value.get_or_insert(used);
                } else {
                    said.by_constant = Some(used);
                }
                said.non_type_value = true;
            }
            Kind::Value if said.by_constant.is_some() && own_evidence => {
                said.as_value.get_or_insert(used);
                said.by_constant = None;
            }
            _ => return false,
        }
        true
    }
}

/// GEN-13: the evidence a type gives about a value parameter depends
/// on whether the type describes the parameter or its destination.
#[derive(Clone, Copy)]
pub(super) enum DescriptorUse {
    /// GEN-13b, TYPE-18: the type of the value itself, as in `type(U)`.
    Exact,
    /// GEN-13a, GEN-5d: a default or forwarded argument can widen.
    Destination,
}

impl DescriptorUse {
    /// TYPE-14, TYPE-18: can a descriptor supply this value? A type
    /// parameter may still stand for `Type`, so leave it open.
    fn admits(self, ty: &Type) -> Option<bool> {
        match ty {
            // GEN-3d, TYPE-9, TYPE-16a: follow the operand.
            Type::Nullable(inner)
            | Type::Keyed(inner, _)
            | Type::StripNull(inner)
            | Type::Atomic(inner)
            | Type::Delta(inner) => self.admits(inner),
            // TYPE-8, TYPE-18: boxing accepts a descriptor, but the
            // boxed value has type `any` whatever it holds.
            Type::Scalar(Scalar::Any) => Some(matches!(self, Self::Destination)),
            Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. } => None,
            _ => Some(*ty == Type::TypeValue),
        }
    }
}

/// The parameters a function, an operator or a native function
/// declares, as written: its configuration parameters (FN-18), then its
/// own, each with whether it is one of configuration.
pub(super) fn parameters(body: &OwnerBody) -> impl Iterator<Item = (&Binder, bool)> {
    body.declaration
        .configuration
        .iter()
        .map(|parameter| (parameter, true))
        .chain(
            body.declaration
                .parameters
                .iter()
                .map(|parameter| (parameter, false)),
        )
}

/// The pack a parameter's type is written in, `...{T}`: its annotation,
/// where that is a pack type.
fn named_pack(body: &OwnerBody, parameter: &Binder) -> Option<Use> {
    parameter.annotation.filter(|annotation| {
        super::constructor_of(body, *annotation) == Some(TypeConstructor::Pack)
    })
}

/// The `for f without key` clause of the pack type `pack`: its
/// callable's input, when one is written.
fn pack_clause(body: &OwnerBody, pack: Use) -> Option<Use> {
    let pack = walk::own(body, pack);
    match body.term(pack.term) {
        Term::Apply { inputs, .. } => inputs
            .iter()
            .any(|input| input.role == Role::Operand(Operand::For))
            .then_some(pack),
        _ => None,
    }
}

impl Reader<'_> {
    // ---- Declarations ----

    /// Points the reader at the owner `owner`, written in `file`, outside
    /// any declaration with generic parameters.
    pub(super) fn enter(&mut self, file: FileId, owner: OwnerId) {
        self.file = file;
        self.owner = owner;
        self.generics.clear();
        self.evidence.clear();
        self.open_lists.clear();
        self.in_signature = false;
        self.reading_struct = false;
        self.value_function = false;
        self.read.clear();
        let test = self.module.tests.iter().any(|test| test.owner == owner);
        self.see_candidates(test);
    }

    /// Reads constants as what is `test` code of the module, or ordinary
    /// code of it, sees the program's candidates (TST-1, UNIT-14).
    fn see_candidates(&mut self, test: bool) {
        let view = crate::TestCandidateScope::of(self.program, self.module, test);
        self.constants.see(view);
    }

    pub(super) fn declaration(&mut self, declaration: &Declaration) -> Detail {
        let detail = self.declaration_signature(declaration);
        // Everything else the declaration writes: its constraints and
        // its body.
        if declaration.owner.is_some() {
            let roots: Vec<Use> = walk::roots(self.body()).collect();
            self.scan(roots);
        }
        detail
    }

    fn declaration_signature(&mut self, declaration: &Declaration) -> Detail {
        // Every declaration of a module has an owner; a stand-in is none.
        let Some(owner) = declaration.owner else {
            return Detail::Plain;
        };
        self.enter(self.module.files[declaration.file].file, owner);
        self.see_candidates(declaration.test_only);
        let body = self.body();
        self.in_signature = true;
        self.reading_struct = declaration.kind == DeclarationKind::Struct;
        // FN-1: a `const fn` of any form, a value candidate of an
        // operator included (GEN-4).
        self.value_function = declaration.kind.role() == Some(BindingRole::Value);
        self.generic_parameters();
        let mut detail = match body.declaration.role {
            // MESH-9: fixed options and an unwritten path, as on an interface.
            OwnerRole::Function if declaration.kind == DeclarationKind::Mesh => {
                Detail::Callable(self.signature_with_path(declaration))
            }
            OwnerRole::Function | OwnerRole::Operator | OwnerRole::NativeFunction => {
                // GEN-39a/b: diagnose an invalid selector mode at its name.
                let dispatch = declaration.kind == DeclarationKind::Dispatch
                    || matches!(declaration.kind.candidate(), Some((_, Some(target)))
                        if self.program.modules[target.module].declarations[target.declaration].kind == DeclarationKind::Dispatch);
                Detail::Callable(self.signature(dispatch))
            }
            OwnerRole::Interface => Detail::Callable(self.signature_with_path(declaration)),
            OwnerRole::Adaptor | OwnerRole::NativeAdaptor => {
                self.serves();
                Detail::Callable(self.fixed_signature())
            }
            OwnerRole::Struct => Detail::Struct(self.structure()),
            OwnerRole::NativeType => Detail::Native(self.native_type(&declaration.name)),
            // UNIT-13: "A constant, `const name: T = expression`, names
            // one ordinary value of the type T."
            OwnerRole::Constant => Detail::Constant(
                super::constant_type(body).map_or(Type::Unknown, |written| self.outermost(written)),
            ),
            _ => Detail::Plain,
        };
        self.in_signature = false;
        // GEN-13: what the signature and the constraints say each plain
        // generic parameter is.
        self.constrained();
        self.settle_kinds(declaration);
        self.judge_open_lists();
        // TYPE-18 applies to the GEN-13 kind, not merely its unmarked
        // spelling: an inferred value parameter named Type remains legal.
        for generic in &self.generics {
            if generic.name == "Type" && generic.kind == GenericKind::Type {
                self.diagnostics.emit(error(
                    Category::Name,
                    codes::NAME_RESERVED,
                    generic.at,
                    "the type parameter name `Type` is reserved for the descriptor type"
                        .to_string(),
                    "TYPE-18",
                ));
            }
        }
        match &mut detail {
            Detail::Callable(signature) => {
                signature.generics = self.generics.clone();
                self.result_only_parameters(signature);
                Self::mark_named_packs(signature);
            }
            Detail::Struct(read) => read.generics = self.generics.clone(),
            _ => {}
        }
        detail
    }

    /// Reads the generic parameters of the declaration being read into
    /// `self.generics`.
    fn generic_parameters(&mut self) {
        let body = self.body();
        let forms = generic_forms(body);
        // TYPE-18: a type pack introduces type names; a value parameter
        // named Type remains an ordinary value and is not reserved.
        for (_, name, form) in &forms {
            if &*name.text == "Type" && matches!(form, Form::Pack(..)) {
                self.diagnostics.emit(error(
                    Category::Name,
                    codes::NAME_RESERVED,
                    self.at(name.span),
                    "the type parameter name `Type` is reserved for the descriptor type"
                        .to_string(),
                    "TYPE-18",
                ));
            }
        }
        // GEN-1: "Generic scope covers the whole declaration", so every
        // parameter is known before the type of any is read: in
        // `<const N: T, T>` the type of `N` is the `T` after it.
        self.generics = forms
            .iter()
            .map(|(_, name, form)| GenericParameter {
                name: name.text.to_string(),
                at: self.at(name.span),
                kind: match form {
                    Form::Plain => GenericKind::Plain,
                    Form::Pack(minimum, maximum) => GenericKind::Pack {
                        minimum: *minimum,
                        maximum: *maximum,
                    },
                    Form::Value => GenericKind::Value(Type::Unknown),
                },
                inferred_list_size: false,
                stated_types: None,
                result_only: false,
                keyed_by_name: false,
            })
            .collect();
        self.evidence = vec![Evidence::default(); self.generics.len()];

        // The type of each value parameter. A size inside one may name
        // another, declared before it or after:
        // `<const N: list<i64, D>, const D: duration>`. So each is read
        // twice: first to learn what it is, with what is reported set
        // aside and nothing recorded; then, with the type of every one
        // known, for the record.
        //
        // `mem::replace` puts an empty sink where the real one was and
        // gives the real one back, to be restored after.
        let reported = std::mem::replace(self.diagnostics, Diagnostics::new());
        let recorded = self.written.len();
        let blocks = self.set_blocks.len();
        self.value_parameter_types(&forms);
        *self.diagnostics = reported;
        self.written.truncate(recorded);
        // Their reports have the numbers of the sink set aside.
        self.set_blocks.truncate(blocks);
        self.read.clear();
        self.value_parameter_types(&forms);
    }

    /// Reads the type of each `const N: V` among `forms` into
    /// `self.generics`.
    fn value_parameter_types(&mut self, forms: &[(&Binder, &TokenSite, Form)]) {
        let body = self.body();
        for (index, (parameter, _, form)) in forms.iter().enumerate() {
            if let (Form::Value, Some(written)) = (form, written_type(body, parameter.annotation)) {
                self.generics[index].kind = GenericKind::Value(self.outermost(written));
            }
        }
    }

    /// The parameters and result of a function, an operator or a native
    /// function.
    fn signature(&mut self, dispatch: bool) -> Signature {
        let body = self.body();
        let mut parameters = Vec::new();
        let mut dependent = Vec::new();
        for (parameter, configuration) in super::declarations::parameters(body) {
            let Some(name) = parameter.parameter_name() else {
                continue;
            };
            let named_pack = named_pack(body, parameter);
            let at = self.at(name.span);
            if let Some(clause) = named_pack.and_then(|pack| pack_clause(body, pack)) {
                dependent.push((at, clause));
            }
            let pack = if named_pack.is_some() {
                Some(Pack::Named)
            } else if parameter.policy == Policy::Pack {
                Some(Pack::Positional)
            } else {
                None
            };
            // `...{T}` holds its type inside the braces.
            let template = parameter.annotation.filter(|annotation| {
                matches!(
                    super::constructor_of(body, *annotation),
                    Some(TypeConstructor::Function(_))
                )
            });
            let ty = match template {
                Some(template) => self.function_type(template),
                None => match named_pack {
                    Some(pack) => type_input(body, pack),
                    None => written_type(body, parameter.annotation),
                }
                .map_or(Type::Unknown, |written| {
                    if dispatch && body.declaration.parameters.first() == Some(parameter) {
                        self.read_once(written, Position::INPUT)
                    } else {
                        self.outermost(written)
                    }
                }),
            };
            let constant = parameter.passing == Passing::Const;
            let has_default = parameter.default.is_some();
            if let Some(default) = default_of(body, parameter) {
                self.note_default(default, Some(&ty));
            }

            parameters.push(Parameter {
                name: name.text.to_string(),
                at,
                configuration,
                constant,
                var: parameter.passing == Passing::Var,
                // FN-16: "`ref low: f64` ... The mark is a mode".
                reference: parameter.passing == Passing::Ref,
                ty,
                pack,
                pack_bounds: cardinality(body, parameter.cardinality),
                has_default,
            });
        }
        for (at, clause) in dependent {
            if let Some(pack) = self.dependent_pack(clause, &parameters) {
                self.dependent_packs.insert(at, pack);
            }
        }
        let result =
            written_type(body, body.root(Slot::Result)).map(|written| self.outermost(written));
        Signature {
            generics: self.generics.clone(),
            parameters,
            result,
            // FN-16: "and its result, `-> ref f64`".
            reference: body.declaration.reference_result,
        }
    }

    /// The signature of an interface or an adaptor. Its configuration
    /// parameters are fixed when the graph is built, "with the mark
    /// written or not" (SVC-7 item 4, SVC-10 item 1), so each is read as
    /// a `const` parameter.
    fn fixed_signature(&mut self) -> Signature {
        let mut signature = self.signature(false);
        for parameter in &mut signature.parameters {
            parameter.constant |= parameter.configuration;
        }
        signature
    }

    /// A mesh or interface has an implicit `path` option (MESH-9,
    /// SVC-3 item 1). It is the last
    /// parameter, so that the others keep the places they are written in,
    /// and stands at the end of the interface's name: no source writes it.
    fn signature_with_path(&mut self, declaration: &Declaration) -> Signature {
        let mut signature = self.fixed_signature();
        if !signature
            .parameters
            .iter()
            .any(|parameter| parameter.configuration && parameter.name == INTERFACE_PATH)
        {
            signature.parameters.push(Parameter {
                name: INTERFACE_PATH.to_string(),
                at: Location::new(declaration.at.file, Span::empty(declaration.at.span.end)),
                configuration: true,
                constant: true,
                var: false,
                reference: false,
                ty: Type::Scalar(Scalar::Str),
                pack: None,
                pack_bounds: (0, None),
                has_default: true,
            });
        }
        // SVC-47: every channel has `reset`, "taken as a `signal`
        // parameter takes one", so it is no `const` parameter. It stands
        // at the start of the name, a place of its own.
        if declaration.kind == DeclarationKind::Interface(InterfaceKind::Channel)
            && !signature
                .parameters
                .iter()
                .any(|parameter| parameter.configuration && parameter.name == CHANNEL_RESET)
        {
            signature.parameters.push(Parameter {
                name: CHANNEL_RESET.to_string(),
                at: Location::new(declaration.at.file, Span::empty(declaration.at.span.start)),
                configuration: true,
                constant: false,
                var: false,
                reference: false,
                ty: Type::Signal,
                pack: None,
                pack_bounds: (0, None),
                has_default: true,
            });
        }
        signature
    }

    /// Reads what an adaptor's `serves` names (SVC-10 item 7). It is read
    /// with the signature: a parameter written with no kind takes it from
    /// the interface's parameter it is written for (SVC-35 item 1).
    fn serves(&mut self) {
        let body = self.body();
        self.served.clear();
        for &(slot, root) in &body.roots {
            if !matches!(slot, Slot::Served(_)) {
                continue;
            }
            let Some(name) = self.name_of(root) else {
                continue;
            };
            let at = self.at(name.span);
            let interface = self.interface_named(root);
            let arguments = super::scan::generic_list(body, root)
                .map(|list| {
                    // ERR-9: a recovered token takes no place.
                    let places: Vec<Use> =
                        super::scan::call_entries(body, list.entries.iter().copied()).collect();
                    let read = self.arguments(
                        &list,
                        Position::OPEN,
                        interface,
                        None,
                        false,
                        &mut Tries::default(),
                    );
                    let mut arguments = Vec::with_capacity(places.len());
                    for (place, argument) in places.into_iter().zip(read) {
                        // A constant is read again once its type is
                        // known (`values::settle_served_arguments`).
                        if matches!(argument, crate::types::Argument::Constant(_)) {
                            self.program.keep_query_source(self.owner, place);
                        }
                        arguments.push((self.location(place), argument));
                    }
                    arguments
                })
                .unwrap_or_default();
            self.served.push(Served {
                name: walk::written_path(body, root).map_or_else(
                    || name.text.to_string(),
                    |path| path.iter().map(|token| &*token.text).collect(),
                ),
                at,
                interface,
                bound: self.binding(root).is_some(),
                arguments,
            });
        }
    }

    /// The interface the name `node` uses is bound to, if it is one.
    fn interface_named(&self, node: Use) -> Option<Id> {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding(node)
        else {
            return None;
        };
        declarations
            .iter()
            .copied()
            .find(|&index| {
                self.program.modules[*module].declarations[index]
                    .kind
                    .interface()
                    .is_some()
            })
            .map(|index| (*module, index))
    }

    /// GEN-1: identify each generic that appears only as a complete,
    /// ordinary result in the signature.
    fn result_only_parameters(&self, signature: &mut Signature) {
        if !signature
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Type))
        {
            return;
        }
        let body = self.body();
        let expressions = body
            .root(Slot::Requires)
            .into_iter()
            .chain(
                super::declarations::parameters(body)
                    .filter_map(|(parameter, _)| default_of(body, parameter)),
            )
            .chain(
                generic_forms(body)
                    .into_iter()
                    .filter_map(|(parameter, _, _)| default_of(body, parameter)),
            );
        let mut mentioned = Vec::new();
        for expression in expressions {
            mentioned.extend(self.named_generics(expression));
        }
        let results = signature
            .result
            .iter()
            .map(|ty| (ty, signature.reference))
            .chain(
                signature
                    .parameters
                    .iter()
                    .filter_map(|parameter| match &parameter.ty {
                        Type::Function(template) => {
                            Some((template.result.as_ref()?, template.reference))
                        }
                        _ => None,
                    }),
            );
        for generic in &mut signature.generics {
            if !matches!(generic.kind, GenericKind::Type) || mentioned.contains(&generic.at) {
                continue;
            }
            let names = |ty: &Type| {
                names_one_of(ty, &[generic.at])
                    || ty.any_part(&|_| false, &|constant| {
                        constant.value.names_one_of(&[generic.at])
                    })
            };
            let direct = |(ty, reference): (&Type, bool)| {
                !reference && matches!(ty, Type::Parameter { at, .. } if *at == generic.at)
            };
            let mut uses = results.clone().filter(|(ty, _)| names(ty)).peekable();
            let only_results = uses.peek().is_some() && uses.all(direct);
            let used_by_generic = self
                .generics
                .iter()
                .any(|other| matches!(&other.kind, GenericKind::Value(ty) if names(ty)));
            let used_by_input = signature
                .parameters
                .iter()
                .any(|parameter| match &parameter.ty {
                    Type::Function(template) => {
                        template.parameters.iter().any(|input| names(input.ty()))
                    }
                    ty => names(ty),
                });
            generic.result_only = only_results && !used_by_generic && !used_by_input;
        }
        for parameter in &mut signature.parameters {
            if let Type::Function(template) = &mut parameter.ty {
                template.result_admits_none = matches!(template.result.as_ref(),
                    Some(Type::Parameter { at, .. }) if signature.generics.iter().any(|generic| generic.at == *at && generic.result_only));
            }
        }
    }

    /// GEN-17a: mark type packs declared with braces (`...{As}`) or
    /// reflected from a function type's named pack (`fn(...{Ps})`).
    fn mark_named_packs(signature: &mut Signature) {
        let reflects = |ty: &Type, at: Location| {
            ty.any_part(
                &|part| {
                    matches!(part, Type::Function(function)
                        if function.named_pack.as_ref().is_some_and(|pack| pack.at == at))
                },
                &|_| false,
            )
        };
        for generic in &mut signature.generics {
            if !matches!(generic.kind, GenericKind::Pack { .. }) {
                continue;
            }
            let at = generic.at;
            generic.keyed_by_name = signature.parameters.iter().any(|parameter| {
                parameter.pack == Some(Pack::Named)
                    && crate::declared::mentions(&parameter.ty, &[at])
                    || reflects(&parameter.ty, at)
            }) || signature
                .result
                .as_ref()
                .is_some_and(|result| reflects(result, at));
        }
    }

    /// The input and result types a callable argument must have (FN-17).
    fn function_type(&mut self, template: Use) -> Type {
        let body = self.body();
        let value =
            super::constructor_of(body, template) == Some(TypeConstructor::Function(Phase::Value));
        let position = if value {
            Position::value("an input of a value function type", "FN-1")
        } else {
            Position::INPUT
        };
        let mut parameters = Vec::new();
        let mut named_pack = None;
        let mut positional_pack = false;
        let template = walk::own(body, template);
        let Term::Apply { inputs, .. } = body.term(template.term) else {
            return Type::Unknown;
        };
        let mut result_input = None;
        for input in inputs {
            let label = match &input.role {
                Role::Param(label, _) => label,
                Role::Operand(Operand::Result) => {
                    result_input = Some(input);
                    continue;
                }
                _ => continue,
            };
            // The input's own node: `T`, `name: T` or `...{T}`.
            let at = body.origin(input.at);
            let written = Some(input.value).filter(|value| !missing(body, *value));
            let pack = written
                .filter(|value| super::constructor_of(body, *value) == Some(TypeConstructor::Pack));
            if pack.is_none()
                && let Some((_, ellipsis)) = at.tokens.iter().find(|(_, token)| token.is_ellipsis())
            {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::PACK_FUNCTION_TYPE,
                    self.at(ellipsis.span),
                    "a function type cannot take a positional pack".to_string(),
                    "FN-17",
                ));
                positional_pack = true;
                continue;
            }
            if let Some(pack) = pack
                && pack_clause(body, pack).is_none()
            {
                if let Some(reflected) = self.reflected_pack(input, pack) {
                    named_pack.get_or_insert(reflected);
                }
                continue;
            }
            let name = label.as_ref().map(|name| name.text.to_string());
            let ty = written_type(body, written)
                .map_or(Type::Unknown, |written| self.read_once(written, position));
            parameters.push(FunctionParameter::Fixed { name, ty });
        }
        let result = result_input
            .and_then(|input| written_type(body, Some(input.value)))
            .map(|written| {
                let position = if value {
                    Position::value("the result of a value function type", "FN-1")
                } else {
                    Position::PLAIN
                };
                self.read_once(written, position)
            });
        let reference = result_input.is_some_and(|input| {
            body.origin(input.at)
                .tokens
                .iter()
                .any(|(_, token)| token.is_ref())
        });
        if positional_pack {
            // The rejected template has no known arity for later calls.
            return Type::Unknown;
        }
        Type::Function(Box::new(FunctionType {
            value,
            parameters,
            named_pack,
            result,
            result_admits_none: false,
            reference,
        }))
    }

    /// The parents and members of a struct.
    fn structure(&mut self) -> StructType {
        let body = self.body();
        let bases: Vec<Use> = body
            .roots
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::Base(_)))
            .filter_map(|(_, base)| written_type(body, Some(*base)))
            .collect();
        let parents: Vec<Type> = bases
            .into_iter()
            .map(|parent| self.outermost(parent))
            .collect();
        let mut fields = Vec::new();
        for member in body
            .declaration
            .members
            .iter()
            .filter(|member| matches!(member.policy, Policy::Field | Policy::Override))
        {
            // A member's name is its first token. It may be a reserved
            // word (LEX-9).
            let Some(name) = member.name.as_ref() else {
                continue;
            };
            // `name = value` has no `:` and no type: it overrides the
            // default of a field a parent declares (TYPE-4).
            let ty = if member.policy == Policy::Field {
                Some(
                    written_type(body, member.annotation)
                        .map_or(Type::Unknown, |written| self.outermost(written)),
                )
            } else {
                None
            };
            let default = default_of(body, member);
            if let Some(default) = default {
                self.note_default(default, ty.as_ref());
            }
            // The default is the member's child that is no type.
            let written = [member.annotation, member.default]
                .into_iter()
                .flatten()
                .filter(|part| !missing(body, *part))
                .find(|part| !super::type_position(body, *part));
            let null_default = written.is_some_and(|written| is_null(body, written));
            let empty_default = written.is_some_and(|written| is_empty_collection(body, written));
            fields.push(Field {
                name: name.text.to_string(),
                at: self.at(name.span),
                ty,
                has_default: member.default.is_some(),
                null_default,
                empty_default,
                default_at: default.map(|default| self.location(default)),
            });
        }
        StructType {
            generics: self.generics.clone(),
            parents,
            fields,
            members: Vec::new(),
            versions: Vec::new(),
            field_agreements: Vec::new(),
        }
    }

    /// GEN-13a, TYPE-18: only the default itself has the declared type.
    /// In `x: Type = type(U)`, U can have any ordinary type.
    fn note_default(&mut self, default: Use, ty: Option<&Type>) {
        self.note_values_in(default);
        self.note_held(default, ty);
    }

    /// GEN-13a, GEN-5d: `expected` is the destination of the default
    /// or generic argument, when known. The value may widen to it.
    pub(super) fn note_held(&mut self, value: Use, expected: Option<&Type>) {
        self.note_admits(
            value,
            expected.and_then(|ty| DescriptorUse::Destination.admits(ty)),
        );
    }

    /// GEN-13a, TYPE-18: `value` stands where a type can, or cannot, be
    /// the value given, as `admits` says. A lone parameter where none can
    /// is no type itself; where that is not known, it stays open.
    pub(super) fn note_admits(&mut self, value: Use, admits: Option<bool>) {
        if self.in_signature
            && let Some((declared, _)) = self.lone_generic(value)
            && let Some(evidence) = self.evidence_of(declared)
        {
            evidence.non_type_value |= admits == Some(false);
            evidence.open |= admits.is_none();
        }
    }

    /// GEN-13: a generic parameter named in an expression of the
    /// signature, a size or a default, is used as a value.
    pub(super) fn note_values_in(&mut self, expression: Use) {
        let body = self.body();
        let written = walk::written(body, [expression]);
        // EXPR-34: `T is S` asks of a type or of a value, so the name before
        // `is` says nothing of its own kind.
        let tested: std::collections::HashSet<TermId> = written
            .iter()
            .filter(|used| {
                matches!(
                    body.term(used.term),
                    Term::Apply {
                        head: Head::Primitive(Primitive::Predicate(Predicate::Is)),
                        ..
                    }
                )
            })
            .filter_map(|used| super::first_operand(body, used.term))
            .map(|left| walk::ungrouped(body, left).term)
            .collect();
        let named: Vec<(Location, Location)> = written
            .into_iter()
            .filter(|used| !tested.contains(&used.term))
            .filter(|used| body.origin(used.site).form == WrittenForm::Name)
            .filter_map(|used| {
                let reference = Use {
                    term: used.term,
                    at: used.site,
                };
                let name = walk::name(body, reference)?;
                match self.binding(reference) {
                    Some(Binding::Local {
                        at,
                        kind: LocalKind::GenericParameter,
                    }) => Some((*at, self.at(name.span))),
                    _ => None,
                }
            })
            .collect();
        for (declared, used) in named {
            self.note_value(declared, used);
        }
    }

    // ---- The kind of a generic parameter (GEN-13) ----

    /// What the signature has said of the plain generic parameter
    /// declared at `declared`; `None` for one that is not plain, or not
    /// of the declaration being read.
    fn evidence_of(&mut self, declared: Location) -> Option<&mut Evidence> {
        let index = self
            .generics
            .iter()
            .position(|generic| generic.at == declared && generic.kind == GenericKind::Plain)?;
        self.evidence.get_mut(index)
    }

    /// Notes a use of a plain generic parameter as a type, at `used`.
    /// Only a use in the signature says what a parameter is: "Infer its
    /// kind from signature positions and constraints."
    pub(super) fn note_type(&mut self, declared: Location, used: Location) {
        if self.in_signature
            && let Some(evidence) = self.evidence_of(declared)
        {
            evidence.as_type.get_or_insert(used);
        }
    }

    /// Notes a use of a plain generic parameter as a value, at `used`.
    pub(super) fn note_value(&mut self, declared: Location, used: Location) {
        if self.in_signature
            && let Some(evidence) = self.evidence_of(declared)
        {
            evidence.as_value.get_or_insert(used);
        }
    }

    /// TYPE-10: a list's size is an integer count. Keep this evidence
    /// for a read in the body (GEN-7), independent of the written kind.
    pub(super) fn note_list_size(&mut self, declared: Location) {
        if self.in_signature
            && let Some(generic) = self
                .generics
                .iter_mut()
                .find(|generic| generic.at == declared && generic.kind == GenericKind::Plain)
        {
            generic.inferred_list_size = true;
        }
    }

    /// Notes a use of a plain generic parameter that may yet say what
    /// it is: as an argument of a type whose declaration is not known.
    pub(super) fn note_open(&mut self, declared: Location) {
        if self.in_signature
            && let Some(evidence) = self.evidence_of(declared)
        {
            evidence.open = true;
        }
    }

    /// Notes a use of a plain generic parameter as an argument of a
    /// struct whose own parameter nothing settles.
    pub(super) fn note_dependent(&mut self, declared: Location) {
        if self.in_signature
            && let Some(evidence) = self.evidence_of(declared)
        {
            evidence.dependent = true;
        }
    }

    /// Notes each generic parameter a constraint of `declaration`
    /// names, and what a membership or an equality says its kind is. Which
    /// kind any other constraint makes it is for the pass that reads
    /// constraints.
    fn constrained(&mut self) {
        let body = self.body();
        for clause in [Slot::Requires, Slot::OrderCondition]
            .into_iter()
            .filter_map(|slot| body.root(slot))
        {
            self.read_constraint_kinds(clause);
        }
    }

    /// Read only kind evidence from a condition, including an order condition.
    fn read_constraint_kinds(&mut self, clause: Use) {
        let body = self.body();
        let written = walk::written(body, [clause]);
        // GEN-3 and GEN-13: read category operands before kinds settle.
        // This also follows a named type's argument kinds in Box<T>.
        let before = std::mem::replace(&mut self.in_signature, true);
        for relation in written.iter().filter(|written| {
            matches!(
                body.term(written.term),
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(_)),
                    ..
                }
            ) && super::has_category(body, written.term)
        }) {
            if let Some(left) = super::first_operand(body, relation.term)
                && (super::type_position(body, left) || self.indexed_pack(left))
            {
                self.outermost(left);
            }
        }
        // GEN-13: "`type(N) in {i64, f64}` constrains the ordinary type
        // of a value parameter N": `N` is a value, whatever else the
        // signature says of it.
        for query in &written {
            if let Some((declared, used)) = self.queried_parameter(query.term) {
                self.note_value(declared, used);
            }
        }
        self.stated_types(clause);
        for declared in self.no_descriptors(clause) {
            if let Some(evidence) = self.evidence_of(declared) {
                evidence.non_type_value = true;
            }
        }
        self.related_kinds(clause, &written);
        self.in_signature = before;
    }

    /// GEN-13b, TYPE-18: the parameters whose value is no type where the
    /// condition `used` holds, `N` of `type(N) == list<i64>`. This says
    /// only what kind a comparison with `N` gives (GEN-13a). The types a
    /// body tries for `N` are [`Self::stated_types`]'s (GEN-7c).
    fn no_descriptors(&self, used: Use) -> Vec<Location> {
        let body = self.body();
        let used = walk::ungrouped(body, used);
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(predicate)),
            inputs,
        } = body.term(used.term)
        else {
            return Vec::new();
        };
        match (predicate, inputs.as_slice()) {
            (Predicate::And, [left, right]) => {
                let mut both = self.no_descriptors(left.value);
                both.extend(self.no_descriptors(right.value));
                both
            }
            // Only what each side says holds of the whole.
            (Predicate::Or, [left, right]) => {
                let mut either = self.no_descriptors(left.value);
                let other = self.no_descriptors(right.value);
                either.retain(|declared| other.contains(declared));
                either
            }
            _ => match self.queried_type(used.term) {
                Some((query, Some(false))) => self
                    .queried_parameter(query)
                    .map(|(declared, _)| declared)
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            },
        }
    }

    /// GEN-13b: where `relation` holds a query `type(N)` to written types,
    /// on either side of `==` or `in`: the query, and whether one of the
    /// types admits a descriptor ([`Self::written_admits`]).
    fn queried_type(&self, relation: TermId) -> Option<(TermId, Option<bool>)> {
        let body = self.body();
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(predicate)),
            inputs,
        } = body.term(relation)
        else {
            return None;
        };
        let [left, right] = inputs.as_slice() else {
            return None;
        };
        let (left, right) = (left.value, right.value);
        let members = match (predicate, body.term(walk::own(body, right).term)) {
            (
                Predicate::Membership,
                Term::Apply {
                    head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                    inputs,
                },
            ) => inputs.iter().map(|input| input.value).collect(),
            (Predicate::Equal | Predicate::Membership, _) => vec![right],
            _ => return None,
        };
        let query = |side: Use| {
            let query = walk::ungrouped(body, side).term;
            self.queried_parameter(query).map(|_| query)
        };
        if let Some(query) = query(left) {
            let told: Vec<_> = members
                .iter()
                .map(|ty| {
                    self.written_admits((self.owner, body, *ty), self.file, DescriptorUse::Exact)
                })
                .collect();
            let admits = if told.contains(&Some(true)) {
                Some(true)
            } else if told.contains(&None) {
                None
            } else {
                Some(false)
            };
            return Some((query, admits));
        }
        // `i64 in {type(N)}` is an equality with its one member.
        let &[member] = members.as_slice() else {
            return None;
        };
        let admits = self.written_admits((self.owner, body, left), self.file, DescriptorUse::Exact);
        Some((query(member)?, admits))
    }

    /// TYPE-18: [`DescriptorUse::admits`] of a type as `owner` writes it in
    /// `file`, or of a category. A type the reader of constants does not
    /// know, `dict<str, i64>`, is told by its form.
    pub(super) fn written_admits(
        &self,
        (owner, body, used): (OwnerId, &OwnerBody, Use),
        file: FileId,
        usage: DescriptorUse,
    ) -> Option<bool> {
        let used = walk::ungrouped(body, used);
        match super::constructor_of(body, used) {
            // Each is its operand, as [`DescriptorUse::admits`] says.
            Some(
                TypeConstructor::Nullable
                | TypeConstructor::StripNull
                | TypeConstructor::Atomic
                | TypeConstructor::Delta,
            ) => {
                let inner = super::type_input(body, used)?;
                return self.written_admits((owner, body, inner), file, usage);
            }
            Some(TypeConstructor::PackMember | TypeConstructor::Pack) => return None,
            Some(_) => return Some(false),
            None => {}
        }
        let written = (owner, body, used);
        if let Some(ty) =
            crate::constant::written_type(written, self.program, file, &self.constants)
        {
            return usage.admits(&ty);
        }
        match body.term(used.term) {
            // `struct` and `enum`, and `error`: `any` was read above.
            Term::Atom(Literal::Category(_)) | Term::Ref(NameKey::Builtin(_)) => Some(false),
            _ => {
                let (_, declaration) = self.sole_declaration(owner, used)?;
                matches!(
                    declaration.kind,
                    DeclarationKind::Struct | DeclarationKind::NativeType
                )
                .then_some(false)
            }
        }
    }

    /// GEN-13a: a bare operand of a comparison has no later reading
    /// that could settle it. Other uses in the same clause still can.
    fn related_kinds(&mut self, clause: Use, written: &[walk::Written]) {
        let body = self.body();
        let mut open: HashMap<_, _> = walk::references(body, clause)
            .filter_map(|reference| {
                let (declared, _) = self.lone_generic(reference)?;
                Some((reference.term, declared))
            })
            .collect();
        // TYPE-10: sizes are integers.
        for (generic, evidence) in self.generics.iter().zip(&mut self.evidence) {
            evidence.non_type_value |= generic.inferred_list_size;
        }
        // A query whose types are all told says nothing more of its
        // parameter; under a `!` it may.
        let negated: Vec<TermId> = written
            .iter()
            .filter_map(|written| match body.term(written.term) {
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(Predicate::Not)),
                    inputs,
                } => Some(inputs.iter().map(|input| input.value)),
                _ => None,
            })
            .flatten()
            .flat_map(|operand| walk::written(body, [operand]))
            .map(|written| written.term)
            .collect();
        for relation in written {
            if let Some((query, Some(_))) = self.queried_type(relation.term)
                && !negated.contains(&relation.term)
                && let Some(subject) = super::first_operand(body, query)
            {
                open.remove(&subject.term);
            }
        }
        let mut relations = Vec::new();
        for relation in written {
            let Term::Apply {
                head: Head::Primitive(Primitive::Predicate(predicate)),
                inputs,
            } = body.term(relation.term)
            else {
                continue;
            };
            let [left, right] = inputs.as_slice() else {
                continue;
            };
            let others = match predicate {
                Predicate::Equal | Predicate::NotEqual => std::slice::from_ref(right),
                Predicate::Membership => {
                    let Term::Apply {
                        head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                        inputs,
                    } = body.term(walk::own(body, right.value).term)
                    else {
                        continue;
                    };
                    inputs.as_slice()
                }
                _ => continue,
            };
            // An expression that needs a later pass leaves its comparison
            // open. A bare name of undetermined kind has no such reading.
            let Some(mut subject) = self.compared(left.value) else {
                continue;
            };
            // `C in {T}` is not reported at C, so T has to be.
            if *predicate == Predicate::Membership && matches!(subject, Compared::Constant) {
                subject = Compared::Fixed(Kind::Value);
            }
            let Some(members) = others
                .iter()
                .map(|other| self.compared(other.value))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            open.remove(&left.value.term);
            for other in others {
                open.remove(&other.value.term);
            }
            relations.push((subject, members));
        }
        for declared in open.into_values() {
            self.note_open(declared);
        }

        // GEN-3c, GEN-13a: propagate type evidence first, so a size
        // compared to a chain of types conflicts at the size alone.
        // Only a settled, homogeneous set supplies its subject's kind.
        // A value found last can still rule out a descriptor, and with
        // it a type the first reading let stand beside a `Type` default:
        // read again until neither kind says more.
        loop {
            let types = self.propagate(&relations, Kind::Type);
            let values = self.propagate(&relations, Kind::Value);
            if !types && !values {
                break;
            }
        }
        // UNIT-10: a constant is reported only beside a type. One that
        // makes a value of a parameter that is none is not, and so that
        // value tells a type it is compared with, `T` of `N in {T, 3}`.
        for evidence in &mut self.evidence {
            if evidence.as_type.is_none()
                && let Some(used) = evidence.by_constant.take()
            {
                evidence.as_value.get_or_insert(used);
            }
        }
        self.propagate(&relations, Kind::Value);
        // What may yet be told of one side may tell the other. A side
        // with a kind of its own is not changed by it.
        loop {
            let mut changed = false;
            for (subject, members) in &relations {
                let sides = || std::iter::once(subject).chain(members);
                if sides().any(|side| side.may_be_told(&self.evidence)) {
                    for side in sides() {
                        changed |= side.leave_open(&mut self.evidence);
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Carries `kind` through `relations`, each a subject and what it is
    /// compared with, until it reaches no more parameters. True when it
    /// reached one.
    fn propagate(&mut self, relations: &[(Compared, Vec<Compared>)], kind: Kind) -> bool {
        let mut reached = false;
        loop {
            let mut changed = false;
            for (subject, members) in relations {
                if !members.is_empty() && members.iter().all(|m| m.kind(&self.evidence) == kind) {
                    changed |= subject.infer(kind, members, &mut self.evidence);
                }
                if subject.kind(&self.evidence) == kind {
                    for member in members {
                        let from = std::slice::from_ref(subject);
                        changed |= member.infer(kind, from, &mut self.evidence);
                    }
                }
            }
            if !changed {
                return reached;
            }
            reached = true;
        }
    }

    /// The generic parameter that `used` is the lone name of, and where the
    /// name is written.
    fn lone_generic(&self, used: Use) -> Option<(Location, Location)> {
        let body = self.body();
        let used = walk::ungrouped(body, used);
        if !matches!(body.term(used.term), Term::Ref(_)) {
            return None;
        }
        match self.binding(used)? {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => Some((*at, self.at(walk::name(body, used)?.span))),
            _ => None,
        }
    }

    /// GEN-13a: what is known before propagating comparison evidence.
    /// None leaves an expression to the reader that can determine its type,
    /// and with it what it is compared with. A value that is known to
    /// admit a type is of no kind either way (TYPE-18).
    fn compared(&self, used: Use) -> Option<Compared> {
        let body = self.body();
        let used = walk::ungrouped(body, used);
        let value = |admits| if admits { Kind::Unknown } else { Kind::Value };
        let kind = match body.term(used.term) {
            Term::Atom(Literal::Category(_) | Literal::Absent) => return None,
            Term::Atom(_) => Kind::Value,
            // TYPE-7: an implied member supplies only the key.
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                inputs,
            } if inputs.len() == 1 => Kind::Value,
            Term::Ref(NameKey::Lexical(path)) => {
                if let Some((declared, at)) = self.lone_generic(used) {
                    let index = self.generics.iter().position(|g| g.at == declared)?;
                    match &self.generics[index].kind {
                        GenericKind::Plain => return Some(Compared::Parameter(index, at)),
                        GenericKind::Value(ty) => value(DescriptorUse::Exact.admits(ty)?),
                        _ => return None,
                    }
                } else if matches!(path.as_slice(), [name] if &*name.text == "Type") {
                    // TYPE-18: the unqualified descriptor has no declaration.
                    Kind::Type
                } else {
                    let (id, declaration) = self.sole_declaration(self.owner, used)?;
                    match declaration.kind {
                        DeclarationKind::Struct
                        | DeclarationKind::Enum
                        | DeclarationKind::NativeType => Kind::Type,
                        DeclarationKind::Constant if !self.constant_admits(used, id)? => {
                            return Some(Compared::Constant);
                        }
                        DeclarationKind::Constant => Kind::Unknown,
                        _ => return None,
                    }
                }
            }
            _ if super::type_position(body, used) => Kind::Type,
            // GEN-8, TYPE-7, EXPR-5: use the constant reader for arithmetic,
            // signed literals, qualified members and enum constructions.
            _ if self.typed_admits(used) == Some(false) => Kind::Value,
            _ => return None,
        };
        Some(Compared::Fixed(kind))
    }

    /// GEN-8, UNIT-13: [`DescriptorUse::admits`] of the type the constant
    /// expression `used` has, as far as the reader of constants tells it.
    fn typed_admits(&self, used: Use) -> Option<bool> {
        DescriptorUse::Exact.admits(self.typed_constant(used, None).ok()?.ty()?)
    }

    /// [`Self::typed_admits`] for the name of the constant `id`, or else
    /// what the type its declaration writes says.
    fn constant_admits(&self, used: Use, id: Id) -> Option<bool> {
        self.typed_admits(used).or_else(|| {
            let (owner, body) = self.body_of(id)?;
            let written = super::constant_type(body)?;
            let file = self.program.modules[id.0].declarations[id.1].at.file;
            self.written_admits((owner, body, written), file, DescriptorUse::Exact)
        })
    }

    /// The one declaration a name of `owner` refers to, if unambiguous.
    fn sole_declaration(&self, owner: OwnerId, used: Use) -> Option<(Id, &Declaration)> {
        let Binding::Declarations {
            module,
            declarations,
        } = self.program.binding_of(owner, used)?
        else {
            return None;
        };
        let &[index] = declarations.as_slice() else {
            return None;
        };
        let declaration = &self.program.modules[*module].declarations[index];
        Some(((*module, index), declaration))
    }

    /// GEN-13b: keeps what each term `type(N) == f64` or `type(N) in
    /// {i64, f64}` of the condition `used` says of the type of `N`, for a
    /// read of `N` in the body (GEN-7a). Only a term that must hold, the
    /// whole condition or a side of its `&&`, says it, and only a type's
    /// own name is evidence (GEN-7c).
    fn stated_types(&mut self, used: Use) {
        let body = self.body();
        let used = walk::ungrouped(body, used);
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(predicate)),
            inputs,
        } = body.term(used.term)
        else {
            return;
        };
        let sides: Vec<Use> = inputs.iter().map(|input| input.value).collect();
        let (Predicate::And | Predicate::Equal | Predicate::Membership, &[left, right]) =
            (predicate, sides.as_slice())
        else {
            return;
        };
        if *predicate == Predicate::And {
            self.stated_types(left);
            self.stated_types(right);
            return;
        }
        let query = walk::ungrouped(body, left).term;
        let Some((declared, _)) = self.queried_parameter(query) else {
            return;
        };
        let members = match body.term(walk::own(body, right).term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                inputs,
            } if *predicate == Predicate::Membership => {
                inputs.iter().map(|input| input.value).collect()
            }
            _ if *predicate == Predicate::Equal => vec![right],
            _ => return,
        };
        let Some(types) = members
            .into_iter()
            .map(|member| self.plain_type_name(member))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        if let Some(generic) = self
            .generics
            .iter_mut()
            .find(|generic| generic.at == declared)
        {
            match &mut generic.stated_types {
                Some(stated) => {
                    stated.retain(|ty| types.iter().any(|other| same_type(ty, other) == Some(true)))
                }
                none => *none = Some(types),
            }
        }
    }

    /// GEN-13: the generic value parameter `N` the query `type(N)` asks
    /// of, a single written name, and where it is written there.
    fn queried_parameter(&self, query: TermId) -> Option<(Location, Location)> {
        let body = self.body();
        if !matches!(
            body.term(query),
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            }
        ) {
            return None;
        }
        let subject = walk::ungrouped(body, super::first_operand(body, query)?);
        if body.origin(subject.at).form != WrittenForm::Name {
            return None;
        }
        let name = walk::name(body, subject)?;
        match self.binding(subject)? {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => Some((*at, self.at(name.span))),
            _ => None,
        }
    }

    /// The plain type `used` names, a scalar or an enum. `None` for a type
    /// function, a generic parameter and any other type.
    fn plain_type_name(&mut self, used: Use) -> Option<Type> {
        let body = self.body();
        let name = walk::ungrouped(body, used);
        let parameter = matches!(
            self.binding(name),
            Some(Binding::Local {
                kind: LocalKind::GenericParameter,
                ..
            })
        );
        if parameter || !matches!(body.term(name.term), Term::Ref(_)) {
            return None;
        }
        Some(self.outermost(used)).filter(plain_value_type)
    }

    /// The generic parameters named by uses inside the node `used` was
    /// made at.
    pub(super) fn named_generics(&self, used: Use) -> impl Iterator<Item = Location> + '_ {
        walk::references(self.body(), used).filter_map(move |reference| {
            match self.binding(reference) {
                Some(Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                }) => Some(*at),
                _ => None,
            }
        })
    }

    /// GEN-13: "Infer its kind from signature positions and
    /// constraints ... Reject conflicting kinds or an unresolved kind
    /// lacking a determining declaration/constraint."
    fn settle_kinds(&mut self, declaration: &Declaration) {
        for index in 0..self.generics.len() {
            if self.generics[index].kind != GenericKind::Plain {
                continue;
            }
            let evidence = self.evidence[index].clone();
            let name = self.generics[index].name.clone();
            let at = self.generics[index].at;
            // A second parameter of one name has been reported as a
            // duplicate (UNIT-12), and no use can name it.
            if self.generics[..index]
                .iter()
                .any(|earlier| earlier.name == name)
            {
                continue;
            }
            match (evidence.as_type, evidence.as_value) {
                // `x: Type = U` with `U == i64 && U == C`: reported at C.
                (Some(_), Some(_)) if evidence.by_constant.is_some() => {}
                (Some(as_type), Some(as_value)) => {
                    // Reported at the later use; the other is shown.
                    let (at, other, other_is) = if as_type.span.start > as_value.span.start {
                        (as_type, as_value, "used as a value here")
                    } else {
                        (as_value, as_type, "used as a type here")
                    };
                    self.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::GENERIC_KIND_CONFLICT,
                            at,
                            format!("`{name}` is used as a type and as a value"),
                            "GEN-13",
                        )
                        .with_related(other, other_is),
                    );
                }
                (Some(_), None) => self.generics[index].kind = GenericKind::Type,
                (None, Some(_)) => {
                    self.generics[index].kind = GenericKind::Value(Type::Unknown);
                    self.argument_typed.insert(at);
                }
                // Something may yet say what it is.
                (None, None) if evidence.open => {
                    self.argument_typed.insert(at);
                }
                // A callable's parameter that its signature does not
                // settle is not rejected where it is declared: a call
                // that supplies no argument for it is (the owner's
                // decision of 2026-11-15 on hgl_spec issue 21, reading
                // 33). A struct is always given its arguments, so
                // nothing later says what its parameter is.
                (None, None) if !self.reading_struct => {
                    self.argument_typed.insert(at);
                }
                (None, None) => {
                    self.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::GENERIC_KIND_UNRESOLVED,
                            self.generics[index].at,
                            format!(
                                "nothing in the signature of `{}` says whether `{name}` is a \
                                 type or a value",
                                declaration.name
                            ),
                            "GEN-13",
                        )
                        .with_note(
                            "use it as a type or as a size in the signature, or declare a \
                             value `const N: i64`",
                        ),
                    );
                }
            }
        }
    }
}
