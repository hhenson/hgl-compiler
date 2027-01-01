//! Types: the types-and-values chapter.

use crate::grammar::is_scalar_type;
use crate::kind::SyntaxKind::{self, *};
use crate::parser::{Bracket, Context, Parser};

use super::expressions::ADDITIVE;

/// The node for a built-in type that takes arguments in angle brackets,
/// by the reserved word it is written with.
fn built_in(word: SyntaxKind) -> Option<SyntaxKind> {
    Some(match word {
        KwTuple => TupleType,
        KwList => ListType,
        KwSet => SetType,
        KwDict => DictType,
        KwRollingWindow => RollingWindowType,
        KwEndpoint => EndpointType,
        KwAtomic => AtomicType,
        KwResult => ResultType,
        KwDelta => DeltaType,
        // `return None` leaves the function; the `Some(...)` around the
        // match is not reached.
        _ => return None,
    })
}

impl Parser<'_> {
    /// `type = type_base, [ "?" ] ;`
    ///
    /// The grammar's `value_type` is parsed as `type` as well: which types
    /// are value types is a question of meaning, for the analyser.
    pub(crate) fn type_(&mut self) {
        self.type_in(false, false);
    }

    /// TYPE-25, GEN-2b: generic arguments can supply a key.
    pub(super) fn key_type(&mut self) {
        self.type_in(true, false);
    }

    /// SVC-42 permits parts inside a subscription's atomic payload.
    pub(super) fn subscription_type(&mut self) {
        self.type_in(true, true);
    }

    fn type_in(&mut self, key: bool, subscription: bool) {
        // LEX-5: a type is always something required, and nothing required
        // is taken across a blank line.
        if !self.goes_on("a type") || !self.enter() {
            return;
        }
        let mark = self.mark();
        // TYPE-14: `T?` is a T or null. TYPE-15: the `?` covers the whole
        // type before it, so it is taken after the base, generic arguments
        // included; `list<f64?>` has its `?` taken by the inner call.
        if self.type_base(key, subscription) && self.eat(Question) {
            self.wrap(mark, NullableType);
        }
        // TYPE-25: the suffix belongs to the whole type, including a
        // possible nullable marker. The two words are contextual.
        if key && self.at_word("with") && self.nth_word(1, "key") {
            self.bump();
            self.bump();
            if self.expect(LBrace) {
                self.nested(Context::PLAIN, |parser| {
                    if parser.at(RBrace) {
                        parser.expected("a key part");
                    }
                    parser.list(RBrace, "a key part", true, |parser| {
                        if parser.at_word("type") {
                            parser.bump();
                        } else {
                            while parser.eat(Dot) {
                                if !parser.expect_member_name() {
                                    break;
                                }
                            }
                        }
                    });
                });
            }
            self.wrap(mark, KeyedType);
        }
        self.leave();
    }

    /// ```text
    /// type_base = "Type" | scalar_type | named_type | tuple_type | list_type | set_type
    ///           | dict_type | rolling_window_type | "signal" | endpoint_type
    ///           | "atomic", "<", value_type, ">" | result_type | "error" | delta_type
    ///           | pack_member | strip_null_type ;
    /// ```
    ///
    /// TYPE-12: "`ref` is no type": `ref<f64>`, `list<ref<f64>>` and
    /// `ref<ref<f64>>` are syntax errors, as `ref` starts no type. It is
    /// a mode of a parameter and of a result (FN-16), read with them.
    ///
    /// False, with a report, when no type starts at the cursor.
    fn type_base(&mut self, key: bool, subscription: bool) -> bool {
        let kind = self.current();
        if is_scalar_type(kind) {
            self.leaf(ScalarType);
            return true;
        }
        // The names of the built-in types are reserved words.
        if kind == KwSignal {
            self.leaf(SignalType);
            return true;
        }
        if kind == KwError {
            self.leaf(ErrorType);
            return true;
        }
        if let Some(node) = built_in(kind) {
            self.built_in_type(node, key, subscription);
            return true;
        }
        if kind != Ident {
            self.expected("a type");
            return false;
        }
        if self.at_word("strip_null") && self.nth(1) == LParen && self.suffix_at(1) {
            self.strip_null_type();
        } else if self.nth(1) == LBracket && self.suffix_at(1) {
            self.pack_member();
        } else {
            self.named_type();
        }
        true
    }

    /// GEN-3: `strip_null_type = "strip_null", "(", type, ")" ;`
    ///
    /// `strip_null` is a contextual name, like `Type`: its meaning comes
    /// from its position (LEX-9, LEX-10).
    fn strip_null_type(&mut self) {
        self.start(StripNullType);
        self.bump();
        // LEX-27: a call is written without a space.
        self.attached(Bracket::Call);
        self.bump();
        let in_angle = self.context.no_gt;
        self.nested(Context::PLAIN, |parser| {
            parser.type_();
            parser.close_type_delimiter(RParen, in_angle);
        });
        self.finish();
    }

    /// GEN-17: `pack_member = IDENTIFIER, "[", IDENTIFIER, "]" ;`
    fn pack_member(&mut self) {
        self.start(PackMemberType);
        self.bump();
        self.attached(Bracket::Index);
        self.bump();
        let in_angle = self.context.no_gt;
        self.nested(Context::PLAIN, |parser| {
            parser.expect_name("a pack key's name");
            parser.close_type_delimiter(RBracket, in_angle);
        });
        self.finish();
    }

    /// GEN-3, GEN-17: a missing inner delimiter leaves the outer angle
    /// closer at the cursor for the surrounding type to consume.
    fn close_type_delimiter(&mut self, close: SyntaxKind, in_angle: bool) {
        if in_angle && matches!(self.current(), Gt | GtEq) {
            self.expected(&crate::parser::describe(close));
        } else {
            self.close(close);
        }
    }

    /// True for `Ps[arg]` with no type suffix. In a type-or-value position
    /// the analyser needs both readings. Keep the ordinary index tree
    /// there and let the pack's binding decide whether it denotes a type.
    pub(crate) fn at_bare_pack_member(&self) -> bool {
        self.at(Ident)
            && self.nth(1) == LBracket
            && self.suffix_at(1)
            && self.nth(2) == Ident
            && self.nth(3) == RBracket
            && self.nth(4) != Question
    }

    /// `named_type = ( IDENTIFIER | qualified_name ), [ generic_arguments ] ;`
    ///
    /// The cursor is on the identifier.
    pub(crate) fn named_type(&mut self) {
        let name = self.position;
        self.start(NamedType);
        self.type_name();
        // GEN-14: in a type position, `<` after a name always opens
        // generic arguments.
        // GEN-14c: but not after a value directly in an argument list.
        if self.at(Lt) && !self.nl() && !self.compares_at(name) {
            self.generic_args();
            self.note_application(name);
        }
        self.finish();
    }

    /// GEN-10, GEN-30: `type_expansion = "...", type ;`. The analyser
    /// decides which pack the pattern names. GEN-32: a brace after the
    /// ellipsis starts no type, so `...{Ks}` fails at the brace.
    pub(crate) fn type_expansion(&mut self) {
        self.start(TypeExpansion);
        self.bump();
        self.type_();
        self.finish();
    }

    /// GEN-10: `tuple_member` and `value_tuple_member` both admit expansions.
    fn tuple_member(&mut self, key: bool) {
        if self.at(Ellipsis) {
            self.type_expansion();
        } else {
            self.type_in(key, false);
        }
    }

    /// ```text
    /// tuple_type = "tuple", "<", [ tuple_member, { ",", tuple_member } ], ">" ;
    /// list_type = "list", "<", type, [ ",", size_expression ], ">" ;
    /// size_expression = additive_expr | "unbounded" ;
    /// set_type = "set", "<", value_type, ">" ;
    /// dict_type = "dict", "<", value_type, ",", type, ">" ;
    /// rolling_window_type = "rolling", "<", value_type, ",", const_expression,
    ///     [ ",", const_expression ], ">" ;
    /// endpoint_type = "endpoint", "<", type, ">" ;
    /// result_type = "result", "<", value_type, ",", value_type, ">" ;
    /// delta_type = "delta", "<", type, ">" ;
    /// ```
    ///
    /// The cursor is on the reserved word.
    fn built_in_type(&mut self, kind: SyntaxKind, key: bool, subscription: bool) {
        self.start(kind);
        self.bump();
        if !self.at(Lt) || self.nl() {
            self.expected("`<`");
            self.finish();
            return;
        }
        // LEX-27: `list<i64>`, not `list <i64>`.
        self.attached(Bracket::Generics);
        self.bump();
        // LEX-5: line breaks do not count inside angle brackets. GEN-14:
        // `>` closes the list there and is no comparison.
        self.nested(Context::ANGLE, |parser| match kind {
            TupleType => {
                // EXPR-8: `tuple<>` is the empty tuple type, so the
                // element list may be empty.
                if !parser.at(Gt) && !parser.at(GtEq) {
                    parser.tuple_member(key);
                    while parser.eat_type_comma() {
                        parser.tuple_member(key);
                    }
                }
            }
            ListType => {
                parser.type_in(key, false);
                if parser.eat_type_comma() {
                    if parser.at_word("unbounded") && matches!(parser.nth(1), Gt | GtEq) {
                        parser.leaf(UnboundedSize);
                    } else {
                        parser.binary_expr(ADDITIVE);
                    }
                }
            }
            DictType | ResultType => {
                parser.type_in(key || kind == DictType, false);
                parser.expect(Comma);
                parser.type_in(key, false);
            }
            RollingWindowType => {
                parser.type_();
                parser.expect(Comma);
                parser.expression();
                if parser.eat(Comma) {
                    parser.expression();
                }
            }
            SetType => parser.key_type(),
            AtomicType if subscription => {
                // Only a key holder can carry inner parts here.
                let holder = matches!(parser.current(), KwTuple | KwList | KwDict | KwResult);
                parser.type_in(holder, false);
            }
            _ => parser.type_(),
        });
        self.close_angle();
        self.finish();
    }

    /// LEX-8: a comma before a named parameter belongs to the parameter
    /// list when the angle list is missing its closing delimiter.
    fn eat_type_comma(&mut self) -> bool {
        if self.at(Comma) && self.nth(1) == Ident && self.nth(2) == Colon {
            return false;
        }
        self.eat(Comma)
    }
}
