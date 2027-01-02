//! What the declarations of a program are, for a target's writers: their
//! names, kinds, fields and signatures. Part of lowering's interface, and
//! the first step to writers that do not read the analysed program.
//!
//! [`Lowered::facts`](crate::Lowered::facts) gives the [`Facts`]. They have
//! no body, and nothing that leads to one: what a body does is in the forms
//! that lowering makes of it ([`crate::code`], [`crate::wire`]). The types
//! they are said with are in [`crate::vocabulary`].

use hgl_analyser::{Declaration, Detail, Module, Program};

use crate::types::fields_of;
use crate::vocabulary::{
    DeclarationKind, EnumMember, GenericParameter, Location, Member, Signature, Type,
};

/// A declaration, by the position of its module in the program and its own
/// position in that module: the two that a [`Type::Named`] has (UNIT-4).
pub type DeclarationId = (usize, usize);

/// The facts of a program's declarations.
///
/// It is a view and is passed by value: `Copy` makes each use a copy of the
/// one reference it holds. What it gives lives as long as the analysed
/// program (`'a`), and not only as long as the view.
///
/// A module or declaration position is one of this program's: of the
/// [`Lowered`](crate::Lowered) that gave the view, and not of another
/// application's (UNIT-14). A method panics on one that is out of range.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    /// Private, so that no writer reaches a body through the facts.
    program: &'a Program,
}

impl<'a> Facts<'a> {
    /// The facts of `program`.
    pub(crate) fn of(program: &'a Program) -> Self {
        Self { program }
    }

    /// How many modules the program has. They are in order of path.
    pub fn modules(self) -> usize {
        self.program.modules.len()
    }

    /// The position of core's module, whose public declarations are the
    /// prelude (UNIT-11). `None` for a program without it.
    pub fn core(self) -> Option<usize> {
        self.program.core()
    }

    /// The path of a module, written with dots (UNIT-1).
    pub fn path(self, module: usize) -> &'a str {
        &self.module(module).path
    }

    /// Whether a module is an application (UNIT-14).
    pub fn is_application(self, module: usize) -> bool {
        self.module(module).application
    }

    /// Every declaration of a module, those of its tests too (TST-1), in
    /// order of position.
    pub fn declarations(self, module: usize) -> impl ExactSizeIterator<Item = DeclarationId> {
        (0..self.module(module).declarations.len()).map(move |declaration| (module, declaration))
    }

    /// The name of a declaration. A candidate has its operator's (GEN-4).
    pub fn name(self, id: DeclarationId) -> &'a str {
        &self.declaration(id).name
    }

    /// Where the name of a declaration is written.
    pub fn at(self, id: DeclarationId) -> Location {
        self.declaration(id).at
    }

    /// What a declaration is.
    pub fn kind(self, id: DeclarationId) -> DeclarationKind {
        self.declaration(id).kind
    }

    /// Whether another module may import a declaration (UNIT-3).
    pub fn is_exported(self, id: DeclarationId) -> bool {
        self.declaration(id).exported
    }

    /// Whether a declaration is a test's or a test scope's (TST-1).
    pub fn is_test_only(self, id: DeclarationId) -> bool {
        self.declaration(id).test_only
    }

    /// The signature of a callable, as it is declared (FN-1). That of an
    /// instance is [`Instance::signature`](crate::instances::Instance).
    /// `None` for a declaration that has no signature. An adaptor has one, for
    /// its options, though no call names it: only a `bind` does (SVC-10,
    /// SVC-11). [`Facts::kind`] tells it from what can be called.
    pub fn signature(self, id: DeclarationId) -> Option<&'a Signature> {
        match self.detail(id) {
            Detail::Callable(signature) => Some(signature),
            _ => None,
        }
    }

    /// The generic parameters of a callable or a struct, in order (GEN-1).
    /// Empty for a declaration that has none.
    pub fn generics(self, id: DeclarationId) -> &'a [GenericParameter] {
        match self.detail(id) {
            Detail::Callable(signature) => &signature.generics,
            Detail::Struct(read) => &read.generics,
            _ => &[],
        }
    }

    /// The fields of a struct, its parents' first and each once (TYPE-4),
    /// with types in its own generic parameters. `None` for a declaration
    /// that is no struct. [`Facts::fields`] has the types of an application.
    pub fn members(self, id: DeclarationId) -> Option<&'a [Member]> {
        match self.detail(id) {
            Detail::Struct(read) => Some(&read.members),
            _ => None,
        }
    }

    /// The fields of the struct `ty`, each with its type under `ty`'s
    /// arguments: the `value: T` of a `Box<i64>` is an `i64` (TYPE-4). In the
    /// order of [`Facts::members`]. `None` where `ty` is no struct.
    pub fn fields(self, ty: &Type) -> Option<Vec<(&'a Member, Type)>> {
        fields_of(self.program, ty)
    }

    /// The members of an enum, in order (TYPE-7). `None` for a declaration
    /// that is no enum.
    pub fn enum_members(self, id: DeclarationId) -> Option<&'a [EnumMember]> {
        match self.detail(id) {
            Detail::Enum(read) => Some(&read.members),
            _ => None,
        }
    }

    /// The read-only properties of a native type, in order (NATIVE-6).
    /// `None` for a declaration that is no native type.
    pub fn properties(self, id: DeclarationId) -> Option<&'a [Member]> {
        match self.detail(id) {
            Detail::Native(read) => Some(&read.properties),
            _ => None,
        }
    }

    /// The type a constant is written with (UNIT-13). `None` for a
    /// declaration that is no constant.
    pub fn constant_type(self, id: DeclarationId) -> Option<&'a Type> {
        match self.detail(id) {
            Detail::Constant(ty) => Some(ty),
            _ => None,
        }
    }

    fn module(self, module: usize) -> &'a Module {
        &self.program.modules[module]
    }

    fn declaration(self, (module, declaration): DeclarationId) -> &'a Declaration {
        &self.module(module).declarations[declaration]
    }

    fn detail(self, (module, declaration): DeclarationId) -> &'a Detail {
        &self.module(module).details[declaration]
    }
}
