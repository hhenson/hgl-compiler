//! Lowering of written types, requirements and instantiations.
//!
//! A builtin type name is a builtin reference; a declared one a lexical
//! reference, or a specialization when generic arguments follow. Every
//! type constructor applies a type primitive to ordered type, value and
//! extent inputs; `unbounded` is an atom distinct from an omitted size
//! (TYPE-10). A requirement is a predicate application, a static
//! selection's operand, or a quantified iteration (GEN-3, GEN-15 to
//! GEN-18).

use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};

use super::super::origin::{TokenRole, TokenSite};
use super::super::terms::{
    CollectionMode, Head, Input, IterationKind, Literal, NameKey, Operand, Phase, Predicate,
    Primitive, ReadMode, Role, Term, TypeConstructor, Use,
};
use super::expressions::{mode_of, operand};
use super::{Kids, Lower, tokens};

impl Lower<'_> {
    /// Every type, requirement, pack and instantiation kind's lowering.
    pub(super) fn type_term(&mut self, node: &SyntaxNode) -> Use {
        use SyntaxKind as K;
        let site = self.origin(node);
        match node.kind() {
            K::ScalarType | K::SignalType | K::ErrorType => match tokens(node).next() {
                Some(word) => self.leaf(Term::Ref(NameKey::Builtin(word.text().into())), site),
                None => self.gap(node),
            },
            // TYPE-10: `unbounded` is the form's word, no name.
            K::UnboundedSize => {
                if let Some(word) = tokens(node).next() {
                    self.retag(site, word.span(), TokenRole::Keyword);
                }
                self.atom(Literal::Unbounded, site)
            }
            K::NamedType => self.named_type(node),
            K::TupleType => self.constructed(node, TypeConstructor::Tuple),
            K::ListType => self.constructed(node, TypeConstructor::List),
            K::SetType => self.constructed(node, TypeConstructor::Set),
            K::DictType => self.constructed(node, TypeConstructor::Dict),
            K::RollingWindowType => self.constructed(node, TypeConstructor::RollingWindow),
            K::EndpointType => self.constructed(node, TypeConstructor::Endpoint),
            K::AtomicType => self.constructed(node, TypeConstructor::Atomic),
            K::ResultType => self.constructed(node, TypeConstructor::Result),
            K::DeltaType => self.constructed(node, TypeConstructor::Delta),
            K::NullableType => self.constructed(node, TypeConstructor::Nullable),
            K::KeyedType => self.constructed(node, TypeConstructor::Keyed),
            K::StripNullType => {
                if let Some(word) = tokens(node).next() {
                    self.retag(site, word.span(), TokenRole::Keyword);
                }
                self.constructed(node, TypeConstructor::StripNull)
            }
            K::PackMemberType => self.pack_member(node),
            K::PackType => self.pack_type(node),
            // A clause outside a pack's braces: its names, readable.
            K::PackFor => {
                let id = self.reserve(site);
                let surviving = self
                    .pack_for(node)
                    .into_iter()
                    .map(|input| input.value)
                    .collect();
                self.set(id, Term::Gap { surviving });
                Use { term: id, at: site }
            }
            K::FunctionType => self.function_type(node),
            K::ConstraintBinary => self.constraint_binary(node),
            K::ConstraintNot => self.predicate(node, Predicate::Not),
            K::ConstraintRelation | K::IsExpr => self.relation(node),
            K::ConstraintCall => self.constraint_call(node),
            K::ConstraintEach => self.quantifier(node, CollectionMode::All),
            K::ConstraintAny => self.quantifier(node, CollectionMode::Any),
            K::ConstraintValue => self.name_term(node),
            K::ConstraintCategory => {
                let words: Vec<String> =
                    tokens(node).map(|token| token.text().to_string()).collect();
                self.atom(Literal::Category(words.join(" ").into()), site)
            }
            K::Instantiation | K::Served => self.instantiation(node),
            _ => self.gap(node),
        }
    }

    /// `-> T`, `...Ts`, `var T` or `requires c`: the type or requirement, which the
    /// wrapper's origin records it stands around.
    pub(super) fn annotation(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let mut kids = Kids::of(node);
        let inner = match kids.take(|_| true) {
            Some(inner) => self.lower(&inner),
            None => {
                let after = self.insertion(
                    node,
                    &[
                        SyntaxKind::Arrow,
                        SyntaxKind::KwRequires,
                        SyntaxKind::Ellipsis,
                        SyntaxKind::KwVar,
                        SyntaxKind::KwConst,
                    ],
                );
                self.missing(node, after)
            }
        };
        self.note_wrapped(site, inner);
        self.finish(node, inner, kids)
    }

    /// A reference made at `node` to the name its tokens write.
    fn name_term(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let path = self.path(node);
        if path.is_empty() {
            return self.gap(node);
        }
        self.leaf(Term::Ref(NameKey::Lexical(path)), site)
    }

    /// `Quote`, `pc::Curve` or `Box<i64>`: a reference, or a
    /// specialization of it (GEN-8).
    fn named_type(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let Some(arguments) = node
            .children()
            .find(|kid| kid.kind() == SyntaxKind::GenericArgs)
        else {
            let mut kids = Kids::of(node);
            kids.kind(SyntaxKind::QualifiedName);
            let reference = self.name_term(node);
            return self.finish(node, reference, kids);
        };
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        kids.kind(SyntaxKind::QualifiedName);
        kids.kind(SyntaxKind::GenericArgs);
        let path = self.path(node);
        let callee = self.leaf(Term::Ref(NameKey::Lexical(path)), site);
        let mut inputs = vec![operand(Operand::Callee, ReadMode::Type, callee)];
        inputs.extend(self.generic_arguments(&arguments));
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `list<f64, 3>`, `dict<K, V>`, `T?`, `strip_null(T)`: a type
    /// constructor applied to its written operands, in order.
    fn constructed(&mut self, node: &SyntaxNode, constructor: TypeConstructor) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let (mut inputs, strays) = match slots_of(constructor) {
            Some(slots) => self.slotted_operands(node, slots),
            None => (self.generic_arguments(node), Vec::new()),
        };
        if constructor == TypeConstructor::Keyed {
            // TYPE-25. Keep each path together, including its leading dot,
            // so the field `.type` stays distinct from the actual type.
            let mut words = tokens(node);
            for word in words.by_ref().take(2) {
                self.retag(site, word.span(), TokenRole::Keyword);
            }
            let mut part = String::new();
            let mut spans = Vec::new();
            for token in words {
                match token.kind() {
                    SyntaxKind::LBrace => {}
                    SyntaxKind::Comma | SyntaxKind::RBrace => {
                        if !part.is_empty() {
                            let path = std::mem::take(&mut part);
                            let key = self.atom(
                                Literal::KeyPart(path.into(), std::mem::take(&mut spans)),
                                site,
                            );
                            inputs.push(operand(Operand::Key, ReadMode::Value, key));
                        }
                    }
                    _ => {
                        spans.push(token.span());
                        part.push_str(token.text());
                    }
                }
            }
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                inputs,
            },
        );
        let constructed = Use { term: id, at: site };
        if strays.is_empty() {
            constructed
        } else {
            self.recovered(node, Some(constructed), &strays)
        }
    }

    /// The operands of a fixed-arity constructor: one edge for each slot
    /// its grammar writes, in order. The commas set the slots apart, so
    /// an operand the parser found missing keeps its place and leaves the
    /// ones written after it where they are (`dict<, V>`, ERR-9). A child
    /// that fills no slot, a node the parser could not place or a second
    /// one in a slot, is no edge: it is returned apart, to be kept under
    /// the constructor's recovery gap.
    fn slotted_operands(
        &mut self,
        node: &SyntaxNode,
        slots: Slots,
    ) -> (Vec<Input>, Vec<SyntaxNode>) {
        let open = self.insertion(node, &[SyntaxKind::Lt, SyntaxKind::LParen]);
        // The children and commas are walked in written order, and each
        // slot records the site that opens it: the first one's after the
        // bracket, a later one's after its comma. With the comma missing
        // (`rolling_window<f64 5s, 0s>`) the parser reads a second operand
        // as the next slot's, and so does the builder; that slot opens
        // where the operand before it ends. A missing operand's gap is
        // pinned at its slot's site.
        let mut sites = vec![open];
        let mut slot = 0;
        let mut occupied = false;
        let mut previous_end = open;
        let mut placed: Vec<(usize, SyntaxNode)> = Vec::new();
        let mut strays = Vec::new();
        // `children_with_tokens` gives each child as a `NodeOrToken`: a
        // node, or a token such as a comma.
        for element in node.children_with_tokens() {
            let kid = match element {
                rowan::NodeOrToken::Node(kid) => kid,
                rowan::NodeOrToken::Token(token) => {
                    if token.kind() == SyntaxKind::Comma {
                        slot += 1;
                        occupied = false;
                        open_slot(&mut sites, slot, token.span().end);
                    }
                    continue;
                }
            };
            if occupied {
                slot += 1;
                open_slot(&mut sites, slot, previous_end);
            }
            // An expression where the type is due (`rolling_window<5s,
            // 0s>`): the parser found the type missing and read the
            // expression as the first extent, so the type's edge stays
            // empty before it. So it does where the expression is itself
            // malformed (`rolling_window<1 ..< 2, 0s>`) and an `Error`
            // node holds it: the first extent keeps its place, and the
            // one after the comma is the second (ERR-9).
            let extent = if kid.kind() == SyntaxKind::Error {
                kid.children()
                    .any(|inner| mode_of(&inner) == ReadMode::Value)
            } else {
                mode_of(&kid) == ReadMode::Value
            };
            if slot < slots.types && slots.types < slots.admitted && extent {
                slot = slots.types;
                open_slot(&mut sites, slot, kid.span().start);
            }
            occupied = true;
            previous_end = kid.span().end;
            // An `Error` node is an operand the parser could not read: it
            // keeps its place and leaves the slot empty.
            if slot >= slots.admitted || kid.kind() == SyntaxKind::Error {
                strays.push(kid);
            } else {
                placed.push((slot, kid));
            }
        }
        // The slots the grammar requires, and any a comma or an operand
        // opened that it admits.
        let total = slots.required.max(sites.len().min(slots.admitted));
        let mut filled: Vec<Option<SyntaxNode>> = vec![None; total];
        for (slot, kid) in placed {
            filled[slot] = Some(kid);
        }
        let mut inputs = Vec::new();
        let mut written_end = open;
        for (slot, operand) in filled.into_iter().enumerate() {
            let extent = slot >= slots.types;
            let (value, mode) = match operand {
                Some(kid) => {
                    written_end = kid.span().end;
                    let mode = if extent {
                        ReadMode::Value
                    } else {
                        mode_of(&kid)
                    };
                    (self.lower(&kid), mode)
                }
                None => {
                    // A required slot nothing opened (`dict<K>`) is missing
                    // after the last operand written.
                    let at = sites.get(slot).copied().unwrap_or(written_end);
                    written_end = at;
                    let mode = if extent {
                        ReadMode::Value
                    } else {
                        ReadMode::Type
                    };
                    (self.missing(node, at), mode)
                }
            };
            inputs.push(Input {
                role: Role::Generic,
                mode,
                value,
                at: value.at,
            });
        }
        (inputs, strays)
    }

    /// `Ps[arg]` in a type position (GEN-17): the pack and the key, each
    /// a name made at the member type.
    fn pack_member(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let names: Vec<_> = tokens(node)
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .collect();
        let mut inputs = Vec::new();
        for (slot, name) in [Operand::Base, Operand::Key].into_iter().zip(&names) {
            let reference = self.leaf(Term::Ref(NameKey::Lexical(vec![TokenSite::of(name)])), site);
            inputs.push(operand(slot, ReadMode::Type, reference));
        }
        if names.len() < 2 {
            let missing = self.missing(node, node.span().end);
            inputs.push(operand(Operand::Key, ReadMode::Type, missing));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::PackMember)),
                inputs,
            },
        );
        let kids = Kids::of(node);
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `{T}` or `{T for f without key}` after `...`: a pack's element
    /// type and its `for` clause (FN-19).
    fn pack_type(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let element = match kids.take(|kid| kid.kind() != SyntaxKind::PackFor) {
            Some(element) => self.lower(&element),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LBrace])),
        };
        let mut inputs = vec![operand(Operand::ElementType, ReadMode::Type, element)];
        if let Some(clause) = kids.kind(SyntaxKind::PackFor) {
            inputs.extend(self.pack_for(&clause));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::Pack)),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `for f without key, index`: a reference to the callable `f`, then
    /// one to each excluded key, all made at the clause (FN-8, FN-19).
    /// As the parser reads it, the callable is the name after `for`,
    /// whatever its spelling, and only the word after the callable may
    /// be the separator `without` (LEX-10): `for without without key`
    /// names a callable `without`.
    fn pack_for(&mut self, node: &SyntaxNode) -> Vec<Input> {
        let site = self.origin(node);
        let mut words = tokens(node).skip_while(|token| token.kind() != SyntaxKind::KwFor);
        words.next();
        let mut words = words.peekable();
        let callable = match words.next_if(|token| token.kind() == SyntaxKind::Ident) {
            Some(callable) => self.leaf(
                Term::Ref(NameKey::Lexical(vec![TokenSite::of(&callable)])),
                site,
            ),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::KwFor])),
        };
        let mut inputs = vec![operand(Operand::For, ReadMode::Value, callable)];
        let Some(without) =
            words.next_if(|token| token.kind() == SyntaxKind::Ident && token.text() == "without")
        else {
            return inputs;
        };
        self.retag(site, without.span(), TokenRole::Keyword);
        for key in words.filter(|token| token.kind() == SyntaxKind::Ident) {
            let key = self.leaf(Term::Ref(NameKey::Lexical(vec![TokenSite::of(&key)])), site);
            inputs.push(operand(Operand::Excluded, ReadMode::Value, key));
        }
        inputs
    }

    /// `const fn(value: i64) -> i64`: a function type with its callable
    /// phase, parameter and result inputs (FN-17).
    fn function_type(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let mut phase = Phase::Temporal;
        for token in tokens(node) {
            if token.kind() == SyntaxKind::Ident && token.text() == "const" {
                phase = Phase::Value;
                self.retag(site, token.span(), TokenRole::Modifier);
            }
        }
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let mut inputs = Vec::new();
        if let Some(list) = kids.kind(SyntaxKind::ParamList) {
            let params: Vec<SyntaxNode> = list.children().collect();
            for param in params {
                inputs.push(self.function_type_param(&param));
            }
        }
        if let Some(result) = kids.kind(SyntaxKind::ReturnType) {
            // The edge stands at the whole `-> ref T`, which holds the
            // `ref`; its value is the type written there (FN-16).
            let at = self.origin(&result);
            let result = self.lower(&result);
            inputs.push(Input {
                at,
                ..operand(Operand::Result, ReadMode::Type, result)
            });
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::Function(phase))),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// One input of a function type: `T`, `name: T` or `...{T}`.
    fn function_type_param(&mut self, param: &SyntaxNode) -> Input {
        let at = self.origin(param);
        let mut seen = tokens(param);
        let label = match (seen.next(), seen.next()) {
            (Some(name), Some(colon))
                if name.kind() == SyntaxKind::Ident && colon.kind() == SyntaxKind::Colon =>
            {
                self.retag(at, name.span(), TokenRole::Label);
                Some(TokenSite::of(&name))
            }
            _ => None,
        };
        let mut kids = Kids::of(param);
        // GEN-10: the bound after a pack is the input's own, not a child
        // the grammar has no place for.
        let cardinality = kids
            .kind(SyntaxKind::Cardinality)
            .map(|bound| self.origin(&bound));
        let value = match kids.take(|_| true) {
            Some(value) => self.lower(&value),
            None => self.missing(param, param.span().end),
        };
        self.note_wrapped(at, value);
        let value = self.finish(param, value, kids);
        self.record(param, value);
        Input {
            role: Role::Param(label, cardinality),
            mode: ReadMode::Type,
            value,
            at,
        }
    }

    /// `a && b` or `a || b` between requirements; the right operand is
    /// read only when the left does not decide (GEN-15).
    fn constraint_binary(&mut self, node: &SyntaxNode) -> Use {
        let predicate = if tokens(node).any(|token| token.kind() == SyntaxKind::PipePipe) {
            Predicate::Or
        } else {
            Predicate::And
        };
        self.predicate(node, predicate)
    }

    /// `!a`, `a && b` or `a || b` over the node's children. An operand's
    /// place is told by the side of the operator it stands on, so a
    /// missing one leaves the other in its own place. The right operand
    /// of `&&` and `||` is conditional (GEN-15).
    fn predicate(&mut self, node: &SyntaxNode, predicate: Predicate) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let inputs = if predicate == Predicate::Not {
            let sole = match kids.take(|_| true) {
                Some(sole) => (self.lower(&sole), mode_of(&sole)),
                None => (self.missing(node, node.span().end), ReadMode::Value),
            };
            vec![operand(Operand::Sole, sole.1, sole.0)]
        } else {
            let operator = tokens(node)
                .find(|token| matches!(token.kind(), SyntaxKind::AmpAmp | SyntaxKind::PipePipe))
                .map_or(node.span().end, |token| token.span().start);
            let left = match kids.take(|kid| kid.span().end <= operator) {
                Some(left) => (self.lower(&left), mode_of(&left)),
                None => (self.missing(node, node.span().start), ReadMode::Value),
            };
            let right = match kids.take(|_| true) {
                Some(right) => self.lower(&right),
                None => self.missing(node, node.span().end),
            };
            vec![
                operand(Operand::Left, left.1, left.0),
                operand(Operand::Right, ReadMode::Conditional, right),
            ]
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(predicate)),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `T in {i64, f64}`, `N == 3`, `T is Shape` (GEN-3, GEN-15), and the test
    /// `shape is Round` of an expression (EXPR-34).
    fn relation(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let mut predicate = Predicate::Equal;
        for token in tokens(node) {
            match (token.kind(), token.text()) {
                (SyntaxKind::Ident, "in") => {
                    predicate = Predicate::Membership;
                    self.retag(site, token.span(), TokenRole::Keyword);
                }
                (SyntaxKind::KwIs, _) | (SyntaxKind::Ident, "is") => {
                    predicate = Predicate::Is;
                    self.retag(site, token.span(), TokenRole::Keyword);
                }
                (SyntaxKind::KwAs, _) => {
                    predicate = Predicate::Cast;
                    self.retag(site, token.span(), TokenRole::Keyword);
                }
                (SyntaxKind::BangEq, _) => predicate = Predicate::NotEqual,
                _ => {}
            }
        }
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        let (first, second) = match predicate {
            Predicate::Membership => (Operand::Element, Operand::Domain),
            _ => (Operand::Left, Operand::Right),
        };
        let left = match kids.take(|_| true) {
            Some(left) => {
                let mode = mode_of(&left);
                (self.lower(&left), mode)
            }
            None => (self.missing(node, node.span().start), ReadMode::Value),
        };
        let right = match kids.take(|_| true) {
            Some(right) => {
                let mode = mode_of(&right);
                (self.lower(&right), mode)
            }
            None => (self.missing(node, node.span().end), ReadMode::Value),
        };
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(predicate)),
                inputs: vec![
                    operand(first, left.1, left.0),
                    operand(second, right.1, right.0),
                ],
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `comparable(T)`, `converts(A, B) -> C` or `eq_{abs: f64}(T, T)`: a
    /// predicate call, its options configuration inputs and its result an input to the callability check (GEN-10, GEN-16).
    fn constraint_call(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        // `pc::comparable(T)`: the qualified name is the callee, at its
        // own origin, as a construction's is.
        let callee = if let Some(qualified) = kids.kind(SyntaxKind::QualifiedName) {
            let path = self.path(node);
            let at = self.origin(&qualified);
            let callee = self.leaf(Term::Ref(NameKey::Lexical(path)), at);
            self.record(&qualified, callee);
            callee
        } else {
            match tokens(node).find(|token| token.kind() == SyntaxKind::Ident) {
                Some(name) => self.leaf(
                    Term::Ref(NameKey::Lexical(vec![TokenSite::of(&name)])),
                    site,
                ),
                None => self.missing(node, node.span().start),
            }
        };
        let mut inputs = vec![operand(Operand::Callee, ReadMode::Value, callee)];
        // GEN-16h: options in braces, as a call's configuration is.
        if let Some(options) = kids.kind(SyntaxKind::OperatorConfig) {
            self.body.origins[site.index()].has_configuration = true;
            inputs.extend(self.configuration(&options));
        }
        let arguments = kids.all(|kid| kid.kind() != SyntaxKind::ReturnType);
        for argument in arguments {
            let value = self.lower(&argument);
            // GEN-16g: one with a modifier is used at the node that holds
            // the modifier, and its value is the operand.
            let (mode, at) = if argument.kind() == SyntaxKind::ConstraintArg {
                let at = self.origin(&argument);
                if let Some(word) = tokens(&argument).next() {
                    self.retag(at, word.span(), TokenRole::Modifier);
                }
                let operand = argument.children().next();
                (operand.as_ref().map_or(ReadMode::Type, mode_of), at)
            } else {
                (mode_of(&argument), value.at)
            };
            inputs.push(Input {
                role: Role::Positional,
                mode,
                value,
                at,
            });
        }
        if let Some(result) = kids.kind(SyntaxKind::ReturnType) {
            let result = self.lower(&result);
            inputs.push(operand(Operand::Result, ReadMode::Type, result));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Call)),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `each T in Ts { c }` or `any T in types(Ts) { c }`: quantified
    /// iteration (GEN-18).
    fn quantifier(&mut self, node: &SyntaxNode, collect: CollectionMode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let binders = self.iteration_binders(node);
        let mut kids = Kids::of(node);
        let domain = match kids.take(|_| true) {
            Some(domain) => self.lower(&domain),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::Ident])),
        };
        let body = match kids.take(|_| true) {
            Some(body) => self.lower(&body),
            None => self.missing(node, self.insertion(node, &[SyntaxKind::LBrace])),
        };
        self.set(
            id,
            Term::Iterate {
                kind: IterationKind::Each,
                domain,
                binders,
                body,
                collect,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// `add<i64, _>` in an `instantiate` item: the materialization of the
    /// named callable with its arguments, `_` an absent one (GEN-8).
    fn instantiation(&mut self, node: &SyntaxNode) -> Use {
        let site = self.origin(node);
        let id = self.reserve(site);
        let mut kids = Kids::of(node);
        // `serves market::ticks` writes its name as a node of its own.
        let target = match kids.kind(SyntaxKind::QualifiedName) {
            Some(qualified) => {
                let path = self.path(node);
                let at = self.origin(&qualified);
                let target = self.leaf(Term::Ref(NameKey::Lexical(path)), at);
                self.record(&qualified, target);
                target
            }
            None => self.name_term_or_missing(node),
        };
        let mut inputs = vec![operand(Operand::Target, ReadMode::Value, target)];
        if let Some(arguments) = kids.kind(SyntaxKind::GenericArgs) {
            inputs.extend(self.generic_arguments(&arguments));
        }
        self.set(
            id,
            Term::Apply {
                head: Head::Primitive(Primitive::Instantiate),
                inputs,
            },
        );
        self.finish(node, Use { term: id, at: site }, kids)
    }

    /// [`Lower::name_term`], or a missing name.
    fn name_term_or_missing(&mut self, node: &SyntaxNode) -> Use {
        if tokens(node).any(|token| token.kind() == SyntaxKind::Ident) {
            self.name_term(node)
        } else {
            self.missing(node, node.span().start)
        }
    }
}

/// The operand slots of a fixed-arity type constructor, as its grammar
/// writes them.
#[derive(Debug, Clone, Copy)]
struct Slots {
    /// How many slots the grammar requires.
    required: usize,
    /// How many it admits: a slot past the required ones stands after
    /// a written comma.
    admitted: usize,
    /// How many of the leading slots are types; the rest are extents.
    types: usize,
}

/// Records that `slot` opens at `at`, and any slot before it that nothing
/// opened at the same site.
fn open_slot(sites: &mut Vec<u32>, slot: usize, at: u32) {
    while sites.len() <= slot {
        sites.push(at);
    }
}

/// The slots of `constructor`, or none where it takes any number of
/// operands (`tuple<…>`) or wraps the one type before it (`T?`).
fn slots_of(constructor: TypeConstructor) -> Option<Slots> {
    let (required, admitted, types) = match constructor {
        // `list<T>` and `list<T, n>`: an element and an optional extent.
        TypeConstructor::List => (1, 2, 1),
        TypeConstructor::Dict | TypeConstructor::Result => (2, 2, 2),
        // `rolling_window<T, maximum>` with an optional minimum.
        TypeConstructor::RollingWindow => (2, 3, 1),
        TypeConstructor::Set
        | TypeConstructor::Endpoint
        | TypeConstructor::Atomic
        | TypeConstructor::Delta
        | TypeConstructor::StripNull => (1, 1, 1),
        _ => return None,
    };
    Some(Slots {
        required,
        admitted,
        types,
    })
}
