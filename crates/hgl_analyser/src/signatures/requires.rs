//! Reads each `requires` clause into its typed tree, [`Requires`] (GEN-3).
//!
//! It runs once the types of the signatures are read, and reports nothing: what
//! is wrong with a clause is the report of the passes before it. A part that is
//! in error, or whose form the tree does not hold, is [`Requires::Unread`].

use hgl_diagnostics::Location;

use crate::TestCandidateScope;
use crate::body::terms::{Aggregate, CoreName, Head, NameKey, Predicate, Primitive};
use crate::body::walk::{own, reached, ungrouped};
use crate::body::{OwnerBody, OwnerId, Site, Slot, Term, Use};
use crate::constant::{self, Constants, Scope};
use crate::constant_terms::missing;
use crate::declared::names_parameter;
use crate::program::{Binding, DeclarationKind, LocalKind, Program};
use crate::read::type_position;
use crate::requires::{Operand, Requires};
use crate::types::{ConstantValue, Detail, GenericKind, GenericParameter, Type};
use crate::written_use::{OperandUses, Written, same_operand};

/// The clause of each declaration, by module and then by declaration. `None`
/// for a declaration that writes none.
pub(crate) fn read_requires(program: &Program) -> Vec<Vec<Option<Requires>>> {
    let constants = Constants::default();
    let mut modules = Vec::with_capacity(program.modules.len());
    for module in &program.modules {
        let mut clauses = Vec::with_capacity(module.declarations.len());
        for (index, declaration) in module.declarations.iter().enumerate() {
            let clause = declaration.owner.and_then(|owner| {
                let body = program.body_tree.owner(owner);
                Some((owner, body, body.root(Slot::Requires)?))
            });
            let Some((owner, body, clause)) = clause else {
                clauses.push(None);
                continue;
            };
            let generics = match module.details.get(index) {
                Some(Detail::Callable(signature)) => signature.generics.as_slice(),
                Some(Detail::Struct(read)) => read.generics.as_slice(),
                _ => &[],
            };
            constants.see(TestCandidateScope::of(
                program,
                module,
                declaration.test_only,
            ));
            let value_type = |at: Location| {
                let generic = generics.iter().find(|generic| generic.at == at)?;
                match &generic.kind {
                    GenericKind::Value(ty) if *ty != Type::Unknown => Some(ty.clone()),
                    _ => None,
                }
            };
            let reader = Reader {
                owner,
                body,
                generics,
                scope: Scope {
                    program,
                    file: module.files[declaration.file].file,
                    parameter: &value_type,
                    arguments: &[],
                    type_packs: &[],
                    present: &[],
                    constants: &constants,
                },
            };
            clauses.push(Some(reader.condition(clause)));
        }
        modules.push(clauses);
    }
    modules
}

/// What an operand of a comparison is.
enum Side {
    /// A type, as the pass over the written types read it.
    Type(Type),
    /// An expression for the reader of constants.
    Value,
    /// A generic parameter of no settled kind, as [`Operand::Open`].
    Open(Operand),
}

/// How a comparison holds the constant beside a generic value parameter to the
/// parameter's type.
#[derive(Clone, Copy, PartialEq)]
enum Relation {
    /// `==` and `!=`, which also take mixed numbers and a box (OPS-2, GEN-3c).
    Equality,
    /// `in`: each member is a value of the parameter's type (GEN-3, GEN-13).
    Membership,
}

/// What is left to do for a run of one connective.
enum Step {
    /// Read the condition.
    Read(Use),
    /// Join the two sides of the connective, which are read.
    Join(Use),
}

/// Reads the clause of one declaration.
struct Reader<'a> {
    owner: OwnerId,
    body: &'a OwnerBody,
    /// The declaration's generic parameters, each of the kind its signature says
    /// (GEN-13).
    generics: &'a [GenericParameter],
    /// What its constants are read with: no argument is given yet.
    scope: Scope<'a>,
}

impl Reader<'_> {
    /// The tree of the condition `used`.
    fn condition(&self, used: Use) -> Requires {
        match self.predicate(used) {
            Some(predicate @ (Predicate::And | Predicate::Or)) => self.joined(used, predicate),
            Some(Predicate::Not) => match self.inputs(used).as_deref() {
                Some(&[sole]) => Requires::Not(Box::new(self.condition(sole))),
                _ => self.unread(used),
            },
            Some(predicate) => self
                .relation(used, predicate)
                .unwrap_or_else(|| self.unread(used)),
            None => self.unread(used),
        }
    }

    /// The parts that one run of `&&`, or of `||`, joins, in written order. The
    /// steps are on a stack of their own, so a long run costs no call stack.
    fn joined(&self, used: Use, predicate: Predicate) -> Requires {
        let mut parts = Vec::new();
        // Each side that is read and not joined: where its parts start, and
        // what it asks of where it is category memberships of one operand.
        let mut sides: Vec<(usize, Option<Written<'_>>)> = Vec::new();
        let mut steps = vec![Step::Read(used)];
        while let Some(step) = steps.pop() {
            match step {
                Step::Read(part) if self.predicate(part) == Some(predicate) => {
                    if let Some(&[first, second]) = self.inputs(part).as_deref() {
                        steps.extend([Step::Join(part), Step::Read(second), Step::Read(first)]);
                    } else {
                        sides.push((parts.len(), None));
                        parts.push(self.unread(part));
                    }
                }
                Step::Read(part) => {
                    let written = self.scope.program.operand_use(self.owner, part);
                    sides.push((parts.len(), written.category_membership()));
                    parts.push(self.condition(part));
                }
                Step::Join(part) => {
                    let (_, right) = sides.pop().expect("the right side is read");
                    let (start, left) = sides.pop().expect("the left side is read");
                    // GEN-3: `T in struct || T in abstract struct` can hold of a
                    // type of which neither side is told alone: it is one part.
                    let asked = (left.zip(right))
                        .filter(|_| predicate == Predicate::Or)
                        .filter(|&(left, right)| same_operand(left, right))
                        .map(|(left, _)| left);
                    if asked.is_some() {
                        parts.truncate(start);
                        parts.push(self.unread(part));
                    }
                    sides.push((start, asked));
                }
            }
        }
        if parts.len() == 1 {
            return parts.remove(0);
        }
        match predicate {
            Predicate::And => Requires::All(parts),
            _ => Requires::Any(parts),
        }
    }

    /// `a == b`, `a != b`, `a in {b, c}` or `a is b`, where its operands are
    /// read.
    fn relation(&self, used: Use, predicate: Predicate) -> Option<Requires> {
        let inputs = self.inputs(used)?;
        let &[left, right] = inputs.as_slice() else {
            return None;
        };
        if !self.complete(&inputs) {
            return None;
        }
        match predicate {
            Predicate::Equal => self.equality(left, right),
            Predicate::NotEqual => Some(Requires::Not(Box::new(self.equality(left, right)?))),
            Predicate::Membership => self.membership(left, right),
            Predicate::Is => Some(Requires::Is(self.tested(left)?, self.tested(right)?)),
            _ => None,
        }
    }

    /// An operand of `is`, which is a type (GEN-3). `T is Shape` alone settles
    /// no kind for `T` (GEN-13a), and asks of the type that the call gives it.
    fn tested(&self, used: Use) -> Option<Type> {
        let used = ungrouped(self.body, used);
        match self.side(used)? {
            Side::Type(ty) => Some(ty),
            Side::Open(_) => self.written(used),
            Side::Value => None,
        }
    }

    fn equality(&self, left: Use, right: Use) -> Option<Requires> {
        Some(match self.compared(left, right, Relation::Equality)? {
            (Operand::Type(left), Operand::Type(right)) => Requires::SameType(left, right),
            (Operand::Value(left), Operand::Value(right)) => Requires::SameValue(left, right),
            (left, right) => Requires::Same(left, right),
        })
    }

    /// GEN-3: a membership of the types or the constants that braces list. Any
    /// other domain is a category, a pack's keys or a constant set.
    fn membership(&self, element: Use, domain: Use) -> Option<Requires> {
        let Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
            inputs,
        } = self.body.term(domain.term)
        else {
            return None;
        };
        let mut sought: Option<Operand> = None;
        let mut listed = Vec::with_capacity(inputs.len());
        for input in inputs {
            let (left, right) = self.compared(element, input.value, Relation::Membership)?;
            // What is sought is read beside each member, and is one operand
            // only where it reads alike beside all of them.
            match &sought {
                None => sought = Some(left),
                Some(before) if alike(before, &left) => {}
                Some(_) => return None,
            }
            listed.push(right);
        }
        Some(Requires::OneOf(sought?, listed))
    }

    /// The two operands of a comparison: both types or both values, but for one
    /// whose kind the call says.
    fn compared(&self, left: Use, right: Use, relation: Relation) -> Option<(Operand, Operand)> {
        let described = |ty| Operand::Value(ConstantValue::Type(Box::new(ty)));
        Some(match (self.side(left)?, self.side(right)?) {
            (Side::Type(left), Side::Type(right)) => (Operand::Type(left), Operand::Type(right)),
            (Side::Value, Side::Value) => {
                // EXPR-9, GEN-13: a constant beside a parameter is read as a
                // value of the parameter's type, as the check of the clause
                // reads it. Two parameters have their own types.
                let (of_left, of_right) = match (self.parameter(left), self.parameter(right)) {
                    (Some(ty), None) => (None, self.expected(right, ty, relation)?),
                    (None, Some(ty)) => (self.expected(left, ty, relation)?, None),
                    _ => (None, None),
                };
                let (left, right) = constant::compared_operands(
                    ((self.owner, left), of_left),
                    ((self.owner, right), of_right),
                    &self.scope,
                )?;
                (Operand::Value(left), Operand::Value(right))
            }
            // TYPE-18: a value that describes a type, beside a type.
            (Side::Value, Side::Type(ty)) => {
                (Operand::Value(self.descriptor(left)?), described(ty))
            }
            (Side::Type(ty), Side::Value) => {
                (described(ty), Operand::Value(self.descriptor(right)?))
            }
            // GEN-13a: a comparison settles no kind beside one that is open.
            (one, other) => (self.alone(one, left)?, self.alone(other, right)?),
        })
    }

    /// The type of the generic value parameter that `used` alone names.
    fn parameter(&self, used: Use) -> Option<&Type> {
        let used = ungrouped(self.body, used);
        let Term::Ref(NameKey::Lexical(_)) = self.body.term(used.term) else {
            return None;
        };
        let Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } = self.scope.program.binding_of(self.owner, used)?
        else {
            return None;
        };
        let parameter = self.generics.iter().find(|each| each.at == *at)?;
        match &parameter.kind {
            GenericKind::Value(ty) => Some(ty),
            _ => None,
        }
    }

    /// The type to read the constant `used` with, which `relation` compares
    /// with a parameter of the type `ty`: `Some(None)` where only a call tells
    /// it. `None` where the constant is in error beside that parameter, or
    /// where the call tells what it is.
    fn expected<'t>(
        &self,
        used: Use,
        ty: &'t Type,
        relation: Relation,
    ) -> Option<Option<&'t Type>> {
        if *ty == Type::Unknown || names_parameter(ty) {
            // EXPR-9: brackets are a list, a set or a dictionary by the type
            // that the call gives the parameter.
            let brackets = constant::contains_aggregate(self.body, used, Aggregate::Sequence);
            return (!brackets).then_some(None);
        }
        let read = constant::typed((self.owner, used), Some(ty), &self.scope).ok()?;
        let taken = relation == Relation::Equality && super::equal_without_fit(ty, read.ty());
        if !taken {
            constant::fit(read, Some(ty), self.scope.program).ok()?;
        }
        Some(Some(ty))
    }

    /// The operand `used`, which is `side`, read with nothing beside it.
    fn alone(&self, side: Side, used: Use) -> Option<Operand> {
        match side {
            Side::Type(ty) => Some(Operand::Type(ty)),
            Side::Open(parameter) => Some(parameter),
            Side::Value => {
                let read = constant::typed((self.owner, used), None, &self.scope).ok()?;
                told(&read.value).then_some(Operand::Value(read.value))
            }
        }
    }

    /// Whether the operand `used` is a type or a value. `None` for one that is
    /// neither here, such as a parameter of the function (GEN-3).
    fn side(&self, used: Use) -> Option<Side> {
        let used = ungrouped(self.body, used);
        let program = self.scope.program;
        if let Term::Ref(NameKey::Lexical(_)) = self.body.term(used.term) {
            return match program.binding_of(self.owner, used)? {
                Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                } => {
                    let parameter = self.generics.iter().find(|each| each.at == *at)?;
                    match parameter.kind {
                        GenericKind::Value(_) => Some(Side::Value),
                        GenericKind::Type => self.written(used).map(Side::Type),
                        GenericKind::Plain => Some(Side::Open(Operand::Open {
                            name: parameter.name.clone(),
                            at: *at,
                        })),
                        GenericKind::Pack { .. } => None,
                    }
                }
                Binding::Local { .. } => None,
                Binding::Declarations {
                    module,
                    declarations,
                } => {
                    let constant = declarations.iter().any(|&index| {
                        program.modules[*module].declarations[index].kind
                            == DeclarationKind::Constant
                    });
                    if constant {
                        Some(Side::Value)
                    } else {
                        self.written(used).map(Side::Type)
                    }
                }
            };
        }
        // `Ps[0]` is written as an expression is, and is a type where the pass
        // over the written types read it as one (GEN-17).
        let entry = matches!(
            self.body.term(used.term),
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            }
        ) && program.written_of(self.owner, used).is_some();
        if entry || type_position(self.body, used) {
            self.written(used).map(Side::Type)
        } else {
            Some(Side::Value)
        }
    }

    /// The type written at `used`. `None` where it, or a constant in it, is not
    /// known: that has been reported (ERR-9), or is left to a later pass.
    fn written(&self, used: Use) -> Option<Type> {
        let ty = &self.scope.program.written_of(self.owner, used)?.ty;
        let open = ty.any_part(
            &|part| matches!(part, Type::Unknown | Type::Hole),
            &|constant| !told(&constant.value),
        );
        (!open).then(|| ty.clone())
    }

    /// The value at `used`, where it is of the type `Type` (TYPE-18).
    fn descriptor(&self, used: Use) -> Option<ConstantValue> {
        let read = constant::typed((self.owner, used), None, &self.scope).ok()?;
        let describes = read.ty().map(constant::non_null) == Some(&Type::TypeValue);
        (describes && told(&read.value)).then_some(read.value)
    }

    /// The operation of the condition at `used`. `None` for what is no
    /// predicate, and for one that the parser recovered.
    fn predicate(&self, used: Use) -> Option<Predicate> {
        match self.body.term(used.term) {
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(predicate)),
                ..
            } => Some(*predicate),
            _ => None,
        }
    }

    /// The operands of the operation at `used`. `None` where one is missing.
    fn inputs(&self, used: Use) -> Option<Vec<Use>> {
        let Term::Apply { inputs, .. } = self.body.term(used.term) else {
            return None;
        };
        (inputs.iter().map(|input| input.value))
            .map(|value| (!missing(self.body, value)).then_some(value))
            .collect()
    }

    /// Whether the parser read all of `operands`, and none asks for the type of
    /// an expression: what `type(N)` is, is told where a call is judged
    /// (GEN-13, TYPE-18).
    fn complete(&self, operands: &[Use]) -> bool {
        reached(self.body, operands.iter().copied())
            .iter()
            .all(|part| {
                !matches!(
                    self.body.term(part.term),
                    Term::Gap { .. }
                        | Term::Apply {
                            head: Head::Primitive(Primitive::TypeQuery),
                            ..
                        }
                )
            })
    }

    /// The condition at `used`, left by where its own term is written, without
    /// the parentheses around it (EXPR-1).
    fn unread(&self, used: Use) -> Requires {
        let term = own(self.body, used).term;
        Requires::Unread(Site {
            owner: self.owner,
            origin: self.body.term_site(term),
        })
    }
}

/// Whether the constant is known but for the generic parameters in it.
fn told(value: &ConstantValue) -> bool {
    constant::worked_out(value) && !constant::contains_unknown(value)
}

/// Whether two readings of one operand came to the same.
fn alike(left: &Operand, right: &Operand) -> bool {
    match (left, right) {
        (Operand::Type(left), Operand::Type(right)) => left == right,
        (Operand::Value(left), Operand::Value(right)) => left.same(right) == Some(true),
        (Operand::Open { at: left, .. }, Operand::Open { at: right, .. }) => left == right,
        _ => false,
    }
}
