//! Expressions: the expressions-and-bindings chapter.

use crate::grammar::can_start_expression;
use crate::kind::SyntaxKind::{self, *};
use crate::parser::{Bracket, Choice, Context, Mark, Parser, Verdict};

/// CTRL-9: "An expression there that contains any other brace is
/// parenthesized." Said where a brace stands bare between `if`, `for`,
/// `switch`, `when` or `while` and the `{` of its body.
const BRACE_BEFORE_BODY: &str =
    "an expression with a brace in it is parenthesized before the `{` of a body";

/// The notes on `str(value)` and `bytes(value)`, which are no expressions
/// (LEX-10). `any(value)` has none: the rule names no other form for it.
const STR_CONVERSION: &str = "a conversion is written `convert<str>(value)`";
const BYTES_CONVERSION: &str = "a conversion is written `convert<bytes>(value)`";

/// The note on a third colon in a slice's brackets (EXPR-35).
const SLICE_PARTS: &str = "a slice is `x[a:b:c]`: a begin, an end and a step";

/// The precedence tier of `+` and `-`: where the grammar's `additive_expr`
/// starts. A list size and a constraint operand are `additive_expr`.
pub(crate) const ADDITIVE: u8 = 5;

const COMPARISON: u8 = 4;

/// The precedence tier of a binary operator, 1 binding loosest; `None` for
/// a token that is not one.
///
/// EXPR-1 gives the order: `||`, `&&`, equality, comparison, additive,
/// multiplicative. EXPR-11 puts `<=>` with the comparisons, and EXPR-34
/// puts `is` and `as` there too. Both take a type on the right.
pub fn binary_tier(kind: SyntaxKind) -> Option<u8> {
    Some(match kind {
        PipePipe => 1,
        AmpAmp => 2,
        EqEq | BangEq => 3,
        Lt | LtEq | Gt | GtEq | Spaceship | KwIs | KwAs => COMPARISON,
        Plus | Minus => ADDITIVE,
        Star | Slash | SlashSlash | Percent => 6,
        _ => return None,
    })
}

/// The message for FN-10: "Parenthesize an anonymous function before
/// calling it or applying an operation to the function itself."
///
/// A function expression may stand bare as a whole value: an argument, the
/// right side of `=`, a returned value. As the operand of an operator, or
/// the thing called, indexed or reached into, it is parenthesized. The
/// expression functions below say whether what they parsed is a bare
/// function expression, so that whoever applies something to it can
/// report it.
const BARE_FN: &str = "an anonymous function is parenthesized before it is called or operated on";

/// What an argument list belongs to, which decides the forms its
/// arguments may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgMode {
    /// A call or a constructor: positional and named arguments.
    Call,
    /// A delta constructor: every argument is named.
    Delta,
}

impl Parser<'_> {
    /// `expression = or_expr ;`
    ///
    /// Parses nothing, with a report, when no expression starts at the
    /// cursor.
    pub(crate) fn expression(&mut self) {
        let mark = self.mark();
        self.binary_expr(1);
        if self.comparison_end != Some(self.position) && self.at(RangeUntil) && !self.nl() {
            self.error(
                "a range is only written as the iterable of a loop",
                "EXPR-16",
                None,
            );
            while self.at(RangeUntil) && !self.nl() {
                self.bump();
                self.binary_expr(1);
            }
            self.wrap(mark, Error);
        }
    }

    /// The six binary levels of the grammar, `or_expr` down to
    /// `multiplicative_expr`, in one function:
    ///
    /// ```text
    /// or_expr = and_expr, { "||", [ operator_configuration ], and_expr } ;
    /// ...
    /// comparison_expr = additive_expr,
    ///     { ( "<" | "<=" | ">" | ">=" | "<=>" | "in" ), [ operator_configuration ], additive_expr
    ///     | "is", type } ;
    /// ...
    /// multiplicative_expr = unary_expr,
    ///     { ( "*" | "/" | "//" | "%" ), [ operator_configuration ], unary_expr } ;
    /// ```
    ///
    /// The levels differ only in their operators, so the operators carry a
    /// tier number and this function parses "an expression of operators at
    /// tier `lowest` or tighter". Its right operand is the same thing one
    /// tier up, which makes each operator left-associative (EXPR-1).
    ///
    /// True when what was parsed is a bare function expression (FN-10).
    pub(crate) fn binary_expr(&mut self, lowest: u8) -> bool {
        // LEX-5: an expression asked for here is required, and nothing
        // required is taken across a blank line.
        if !self.goes_on("an expression") || !self.enter() {
            return false;
        }
        let mark = self.mark();
        let membership = lowest <= COMPARISON && self.pack_key_membership_ahead();
        let bare_fn = if membership {
            self.pack_key_membership();
            false
        } else {
            self.unary_expr()
        };
        let bare_fn = self.binary_tail(mark, lowest, bare_fn, membership);
        self.leave();
        bare_fn
    }

    /// Continue an expression from its already-read left operand.
    fn binary_tail(&mut self, mark: Mark, lowest: u8, mut bare_fn: bool, membership: bool) -> bool {
        while self.comparison_end != Some(self.position) {
            let operator = self.current();
            // EXPR-21, LEX-10: only after an operand can a name be
            // the membership operator. As an Ident it still begins a
            // statement across a logical line break (LEX-5 below).
            let tier = if self.at_word("in") {
                COMPARISON
            } else if let Some(tier) = binary_tier(operator) {
                tier
            } else {
                break;
            };
            // GEN-14: inside generic arguments `>` closes the list.
            // GEN-17 membership is a comparison expression of its own.
            // EXPR-34: `x is Round + 1` is no sum. The grammar has only
            // another comparison, or a looser operator, after the type.
            if tier < lowest
                || tier > COMPARISON && self.type_test_end == Some(self.position)
                || membership && tier >= COMPARISON
                || (operator == Gt && self.context.no_gt)
            {
                break;
            }
            // LEX-5, LEX-14: symbols such as `-` continue across one break.
            if self.nl() || self.field_after_default() {
                break;
            }
            if bare_fn {
                // The left operand: `fn(x) { ... } + 1`.
                self.error(BARE_FN, "FN-10", None);
                bare_fn = false;
            }
            self.bump();
            // EXPR-34: a test or cast takes a type and no options.
            if matches!(operator, KwIs | KwAs) {
                self.type_();
                self.type_test_end = Some(self.position);
                self.wrap(mark, IsExpr);
                continue;
            }
            self.operator_config();
            let operand = self.position;
            if self.binary_expr(tier + 1) {
                // The right operand: `1 + fn(x) => x`.
                self.error_behind(operand, BARE_FN, "FN-10");
            }
            // Wrapping from the same mark each time nests to the left:
            // `a - b - c` is `(a - b) - c`.
            self.wrap(mark, BinaryExpr);
        }
        bare_fn
    }

    /// `iterable = range | expression` (EXPR-16). Read the additive
    /// prefix once so a normal iterable can continue with looser operators.
    pub(super) fn loop_iterable(&mut self) {
        if self.pack_key_membership_ahead() {
            self.binary_expr(1);
            return;
        }
        let mark = self.mark();
        let bare_fn = self.binary_expr(ADDITIVE);
        if self.comparison_end != Some(self.position) && self.at(RangeUntil) && !self.nl() {
            if bare_fn {
                self.error(BARE_FN, "FN-10", None);
            }
            self.bump();
            if self.binary_expr(ADDITIVE) {
                self.error(BARE_FN, "FN-10", None);
            }
            self.restrict_runs(mark, true);
            self.wrap(mark, RangeExpr);
        } else {
            self.binary_tail(mark, 1, bare_fn, false);
        }
    }

    /// GEN-17 writes membership as `IDENTIFIER, "in", "arg_keys", "(", IDENTIFIER, ")"`.
    /// LEX-5: one line break can follow `in` outside a list.
    fn pack_key_membership_ahead(&self) -> bool {
        self.at(Ident)
            && self.nth_word(1, "in")
            && !self.nl_at(1)
            && !self.cut_at(2)
            // LEX-10: a bare `arg_keys` can name an ordinary collection.
            && self.nth_word(2, "arg_keys")
            && self.nth(3) == LParen
            && !self.nl_at(3)
    }

    fn pack_key_membership(&mut self) {
        self.start(PackKeyMembership);
        self.leaf(NameExpr);
        self.bump(); // `in`
        self.bump(); // `arg_keys`
        self.attached(Bracket::Call);
        self.bump();
        self.nested(Context::PLAIN, |parser| {
            if parser.at(Ident) {
                parser.leaf(NameExpr);
            } else {
                parser.expected("a pack name");
            }
            parser.close(RParen);
        });
        self.finish();
    }

    /// `unary_expr = ( "-" | "!" ), [ operator_configuration ], unary_expr | postfix_expr ;`
    ///
    /// True when what was parsed is a bare function expression (FN-10).
    fn unary_expr(&mut self) -> bool {
        if !matches!(self.current(), Minus | Bang) {
            return self.postfix_expr();
        }
        if !self.enter() {
            return false;
        }
        self.start(UnaryExpr);
        self.bump();
        // The operand is required, so one line break before it is ignored
        // (LEX-5): `-` alone is no expression.
        if self.goes_on("an expression") {
            self.operator_config();
            if self.goes_on("an expression") {
                let operand = self.position;
                if self.unary_expr() {
                    // The operand of a prefix operator: `!fn() { ... }`.
                    self.error_behind(operand, BARE_FN, "FN-10");
                }
            }
        }
        self.finish();
        self.leave();
        false
    }

    /// ```text
    /// operator_configuration = "{", configuration_argument, { ",", configuration_argument }, [ "," ], "}" ;
    /// configuration_argument = member_name, ":", expression ;
    /// ```
    ///
    /// EXPR-10: a brace of named entries directly after an operator is its
    /// configuration, not a block that is the operand. The cursor is just
    /// after the operator; nothing is parsed when no configuration is
    /// there.
    fn operator_config(&mut self) {
        if !self.at(LBrace) || self.cut() {
            return;
        }
        let named = self.nth_member_name(1) && self.nth(2) == Colon;
        // `a /{} b`: braces with nothing in them and an operand after
        // them. An empty block as the operand, `a / {}`, has none.
        let empty = self.nth(1) == RBrace && can_start_expression(self.nth(2)) && !self.nl_at(2);
        if !(named || empty) {
            return;
        }
        self.configuration();
    }

    /// ```text
    /// operator_configuration = "{", configuration_argument, { ",", configuration_argument }, [ "," ], "}" ;
    /// configuration_argument = member_name, ":", expression ;
    /// ```
    ///
    /// The braces of named entries the cursor is on: an operator's
    /// configuration (EXPR-10), and a run's, written the same way after
    /// `eval` or `run` and after `run_config` in an `inject` (RUN-6).
    pub(crate) fn configuration(&mut self) {
        self.configuration_entries(false);
    }

    /// ERR-8, LEX-10: only the bare capture form reserves this option.
    fn configuration_entries(&mut self, capture: bool) {
        let mut first = true;
        self.start(OperatorConfig);
        if self.nth(1) == RBrace {
            self.error(
                "an operator configuration has at least one entry",
                "EXPR-10",
                None,
            );
        }
        self.bump();
        // LEX-5: line breaks do not count inside a configuration.
        self.nested(Context::PLAIN, |parser| {
            parser.list(RBrace, "a configuration entry", true, |parser| {
                if !(parser.at_member_name() && parser.nth(1) == Colon) {
                    return;
                }
                if capture && (!first || !parser.at_word("restart")) {
                    parser.error("capture takes one option named `restart`", "ERR-8", None);
                }
                first = false;
                parser.start(ConfigArg);
                parser.bump();
                parser.bump();
                // EXPR-10 gives a braced entry the binding and ordinary
                // checks of a named argument, which FN-17 admits a
                // generic function reference to: `route{action: same<i64>}`.
                if !parser.function_reference(RBrace) {
                    parser.expression();
                }
                parser.finish();
            });
        });
        self.finish();
    }

    /// ```text
    /// postfix_expr = primary_expr, { call_suffix | index_suffix | member_suffix | "?" } ;
    /// call_suffix = [ operator_configuration ], "(", [ arguments ], ")" ;
    /// index_suffix = "[", ( expression | slice ), "]" ;
    /// member_suffix = ".", member_name ;
    /// ```
    ///
    /// `IDENTIFIER, call_suffix`: a name and a call's arguments, and no
    /// suffix more, as a statement (UNIT-14). The cursor is at the name.
    pub(crate) fn named_call_stmt(&mut self) {
        self.start(ExprStmt);
        let mark = self.mark();
        self.start(NameExpr);
        self.bump();
        self.finish();
        self.call_suffix();
        self.wrap(mark, CallExpr);
        self.finish();
    }

    /// EXPR-10: a named-entry brace before a call's parentheses is its
    /// configuration. In a control header the brace opens the body.
    pub(super) fn call_configuration_at(&self, brace: usize) -> bool {
        if self.nth(brace) != LBrace
            || self.nl_at(brace)
            || self.context.no_brace
            || !(self.nth(brace + 1) == RBrace
                || self.nth_member_name(brace + 1) && self.nth(brace + 2) == Colon)
        {
            return false;
        }
        // A body can also start with a name and a colon, as in a
        // struct following a constraint. Only the call has `(` after
        // the closing brace. Entries may themselves contain braces.
        self.matching_brace(brace)
            .is_some_and(|close| self.nth(close + 1) == LParen && !self.nl_at(close + 1))
    }

    /// Reports the opening parenthesis as the token expected after configuration.
    fn call_suffix(&mut self) {
        self.configured_suffix(false);
    }

    fn configured_suffix(&mut self, capture: bool) {
        if self.call_configuration_at(0) {
            self.configuration_entries(capture);
        }
        if self.at(LParen) && !self.nl() {
            self.attached(Bracket::Call);
            self.arg_list(ArgMode::Call);
        } else {
            self.expected("`(`");
        }
    }

    /// The expression suffix introduced at this offset, with the same
    /// line-break rules used when parsing it.
    pub(super) fn postfix_kind_at(&self, offset: usize) -> Option<SyntaxKind> {
        let kind = match self.nth(offset) {
            // LEX-27: a call or index bracket on the same line still
            // belongs to the operand, and its spacing is checked later.
            LParen if self.suffix_at(offset) => CallExpr,
            LBrace if self.call_configuration_at(offset) => CallExpr,
            LBracket if self.suffix_at(offset) => IndexExpr,
            // LEX-5: `.` can continue the preceding line.
            Dot if !self.nl_at(offset) => MemberExpr,
            // TYPE-15: `?` is only a type suffix.
            _ => return None,
        };
        Some(kind)
    }

    /// True when what was parsed is a bare function expression (FN-10).
    fn postfix_expr(&mut self) -> bool {
        let mark = self.mark();
        let start = self.position;
        let capture = self.at_word("capture");
        let bare_fn = self.primary_expr();
        if self.position == start {
            // No operand, so nothing for a suffix to apply to.
            return false;
        }
        self.postfix_tail(mark, bare_fn, capture.then_some(start + 1))
    }

    /// EXPR-1: continue a primary or a shorter generic call with its suffixes.
    fn postfix_tail(&mut self, mark: Mark, mut bare_fn: bool, capture_at: Option<usize>) -> bool {
        while self.comparison_end != Some(self.position) {
            let Some(mut kind) = self.postfix_kind_at(0) else {
                break;
            };
            if bare_fn {
                // The thing called: `fn(x) { ... }(7)`.
                self.error(BARE_FN, "FN-10", None);
                bare_fn = false;
            }
            match kind {
                CallExpr => self.configured_suffix(capture_at == Some(self.position)),
                IndexExpr => {
                    self.attached(Bracket::Index);
                    if self.index_suffix().is_some() {
                        kind = SliceExpr;
                    }
                }
                _ => self.member_suffix(),
            }
            self.wrap(mark, kind);
        }
        bare_fn
    }

    /// ```text
    /// index_suffix = "[", ( expression | slice ), "]" ;
    /// slice = [ expression ], ":", [ expression ], [ ":", [ expression ] ]
    ///       | [ expression ], "::", [ expression ] ;
    /// ```
    ///
    /// The cursor is on the `[`. Of a slice (EXPR-35) this gives the
    /// position of its first colon, for a report where one has no place.
    pub(crate) fn index_suffix(&mut self) -> Option<usize> {
        self.index_suffix_in(Context::INDEX)
    }

    /// As [`Parser::index_suffix`], for brackets directly on an assignment
    /// target (`place`), where a slice is never assigned (EXPR-35,
    /// condition 7).
    pub(crate) fn place_index_suffix(&mut self) -> Option<usize> {
        self.index_suffix_in(Context::PLACE_INDEX)
    }

    fn index_suffix_in(&mut self, context: Context) -> Option<usize> {
        self.bump();
        self.nested(context, |parser| {
            let mark = parser.mark();
            if !matches!(parser.current(), Colon | ColonColon) {
                parser.expression();
            }
            let mut slice = None;
            if matches!(parser.current(), Colon | ColonColon) {
                // EXPR-35, GEN-14: a slice colon already stands at this
                // bracket level, so no comparison trial in the begin
                // expression may expose another `::` here.
                parser.restrict_runs(mark, false);
                slice = Some(parser.position);
                // LEX-17: `::` is one token, and leaves the end out.
                let end = parser.at(Colon);
                parser.bump();
                if end {
                    parser.slice_part();
                }
                if !end || parser.eat(Colon) {
                    parser.slice_step(Self::slice_part);
                }
                if matches!(parser.current(), Colon | ColonColon) {
                    parser.expected_with("`]`", Some("EXPR-35"), Some(SLICE_PARTS));
                }
            }
            parser.close(RBracket);
            slice
        })
    }

    /// The end or the step of a slice, which may be left out (EXPR-35,
    /// condition 1).
    fn slice_part(&mut self) {
        if !matches!(self.current(), Colon | ColonColon | RBracket) {
            let mark = self.mark();
            self.expression();
            // EXPR-35, GEN-14: a slice colon already precedes this part,
            // so no comparison trial here may expose a `::` at this level.
            self.restrict_runs(mark, false);
        }
    }

    /// Runs `parse` on the step of a slice. No `::` of the slice's can
    /// follow its step (EXPR-35), so `a::b` there is a qualified name,
    /// whatever `a` is (UNIT-2).
    fn slice_step(&mut self, parse: impl FnOnce(&mut Self)) {
        self.nested(self.context.within_slice_part(), parse);
    }

    /// `member_suffix = ".", member_name ;` with the cursor on the `.`.
    pub(crate) fn member_suffix(&mut self) {
        self.bump();
        // LEX-9: `time` may name a member.
        self.expect_member_name();
    }

    /// ```text
    /// primary_expr = literal | IDENTIFIER | qualified_name | "(", expression, ")"
    ///              | tuple_literal | sequence_literal | typed_constructor
    ///              | delta_constructor | error_constructor | type_of | pack_loop | function_expr
    ///              | if_expression | eval_expression | run_expression | block ;
    /// literal = INTEGER_LITERAL | FLOAT_LITERAL | STRING_LITERAL | TEMPORAL_LITERAL
    ///         | "true" | "false" | "null" ;
    /// ```
    ///
    /// True when what was parsed is a function expression (FN-10).
    fn primary_expr(&mut self) -> bool {
        match self.current() {
            // A duration is one of the forms of `TEMPORAL_LITERAL`.
            Int | Float | Str | Duration | Tenor | Temporal | KwTrue | KwFalse | KwNull => {
                self.leaf(Literal);
            }
            // TYPE-18: one unevaluated expression; `type` stays a soft word.
            Ident if self.at_word("type") && self.nth(1) == LParen && self.suffix_at(1) => {
                self.start(TypeOfExpr);
                self.bump();
                self.attached(Bracket::Call);
                self.bump();
                self.nested(Context::PLAIN, |parser| {
                    parser.expression();
                    parser.close(RParen);
                });
                self.finish();
            }
            // UNIT-13, LEX-10: keep the modifier of a following named
            // function. Across a break before `fn`, `const` can be the value.
            Ident
                if self.broken()
                    && self.at_word("const")
                    && !self.broken_at(1)
                    && self.nth(1) == KwFn
                    && self.nth(2) == Ident =>
            {
                self.expected("an expression")
            }
            Ident => self.name_expr(),
            // `delta` is a reserved word. In an expression it begins a
            // delta constructor and nothing else.
            KwDelta => self.delta_constructor(),
            // TYPE-7: "Where a position expects the enum's type,
            // `.member` names one too". After an operand a `.` reaches
            // into it; here, where an operand is due, it begins one.
            Dot => {
                self.start(ImpliedMember);
                self.bump();
                self.expect_member_name();
                self.finish();
            }
            // LEX-10: `error(...)` is a constructor, though `error` is
            // reserved where a name is expected. It is a call, so its `(`
            // touches it (LEX-27).
            KwError if self.nth(1) == LParen && self.suffix_at(1) => {
                self.start(TypeCall);
                self.bump();
                self.attached(Bracket::Call);
                self.arg_list(ArgMode::Call);
                self.finish();
            }
            KwStr | KwBytes | KwAny if self.nth(1) == LParen && self.suffix_at(1) => {
                self.scalar_type_call();
            }
            LParen => self.paren_expr(),
            LBracket => self.sequence_expr(),
            // FN-10, UNIT-13: a named function on the next line is
            // a declaration, even when the previous value is missing.
            KwFn if self.broken() && self.nth(1) == Ident => self.expected("an expression"),
            KwFn => {
                self.function_expr();
                return true;
            }
            KwIf => self.if_expr(),
            // RUN-1, TST-17: `run` is a reserved word (LEX-10), and
            // begins a run in real time wherever an operand is due. Where
            // that has no place is the analyser's to say (`run.position`).
            KwEval => self.run_form(EvalExpr),
            KwRun => self.run_form(RunExpr),
            // CTRL-9: before the body of an `if`, `for`, `switch`, `when`
            // or `while`, the first `{` opens the body. It is left for
            // the statement to take.
            LBrace if self.context.no_brace => {
                self.expected_with("an expression", Some("CTRL-9"), Some(BRACE_BEFORE_BODY))
            }
            LBrace if self.nth(1) == KwFor && self.pack_comprehension_ahead() => {
                self.pack_comprehension();
            }
            LBrace => match self.braced_collection_ahead() {
                Verdict::Yes => self.braced_collection(),
                Verdict::No => self.block(),
                // EXPR-9, CTRL-10: a sole expression may expose a
                // comma only when its guard selects comparisons.
                Verdict::Both => {
                    self.start(Block);
                    self.bump();
                    self.nested(Context::LIST, |parser| {
                        parser.start(ExprStmt);
                        parser.expression();
                        parser.finish();
                        parser.close(RBrace);
                    });
                    self.finish();
                }
            },
            _ => self.expected("an expression"),
        }
        false
    }

    /// LEX-10: "`str(value)`, `bytes(value)`, and `any(value)` are no
    /// expressions, and each rejects as a token that begins none does".
    /// The cursor is on the type's name, with a `(` after it. The call is
    /// kept in one `Error` node, so it is reported once. The report is on
    /// the name, also where a line break stands before it (LEX-5): the
    /// expression is not missing there, it is written wrong.
    fn scalar_type_call(&mut self) {
        let note = match self.current() {
            KwStr => Some(STR_CONVERSION),
            KwBytes => Some(BYTES_CONVERSION),
            _ => None,
        };
        let message = format!("expected an expression, found `{}`", self.text(0));
        self.error(&message, "LEX-10", note);
        self.start(Error);
        self.bump();
        self.arg_list(ArgMode::Call);
        self.finish();
    }

    /// EXPR-9, CTRL-10: only a delimiter after the first complete
    /// expression distinguishes a collection from the expression of a block.
    fn braced_collection_ahead(&mut self) -> Verdict {
        if matches!(self.nth(1), Colon | Comma) || self.nth_member_name(1) && self.nth(2) == Colon {
            return Verdict::Yes;
        }
        if !can_start_expression(self.nth(1)) {
            return Verdict::No;
        }
        self.choose(Choice::BracedCollection, |parser| {
            parser.bump();
            let before = parser.errors;
            let split = parser.nested(Context::LIST, |parser| {
                let mark = parser.mark();
                parser.expression();
                parser.may_split(mark)
            });
            match parser.current() {
                Colon | Comma if parser.errors == before => Verdict::Yes,
                RBrace if split && parser.errors == before => Verdict::Both,
                _ => Verdict::No,
            }
        })
    }

    fn braced_collection(&mut self) {
        let mark = self.mark();
        self.bump();
        let kind = self.nested(Context::LIST, |parser| {
            if matches!(parser.current(), Colon | Comma) {
                let keyed = parser.at(Colon);
                parser.bump();
                parser.close(RBrace);
                return if keyed { KeyedExpr } else { SetExpr };
            }
            let mut keyed = None;
            parser.list(RBrace, "a collection entry", true, |parser| {
                let first = parser.position;
                let mark = parser.mark();
                // LEX-9: even a reserved word can name a struct field.
                // Literal words retain their value in a dictionary key.
                if parser.at_member_name()
                    && parser.nth(1) == Colon
                    && !matches!(parser.current(), KwTrue | KwFalse | KwNull)
                {
                    parser.leaf(NameExpr);
                } else if can_start_expression(parser.current()) {
                    parser.expression();
                } else {
                    return;
                }
                let pair = parser.eat(Colon);
                if pair {
                    parser.expression();
                    parser.restrict_runs(mark, false);
                    parser.wrap(mark, SequencePair);
                }
                if *keyed.get_or_insert(pair) != pair {
                    parser.error_behind(
                        first,
                        "a collection holds values or key/value entries, not both",
                        "EXPR-9",
                    );
                }
            });
            if keyed == Some(true) {
                KeyedExpr
            } else {
                SetExpr
            }
        });
        self.wrap(mark, kind);
    }

    /// A brace and `for` can also open a block whose first statement is a loop.
    /// The pack form has a colon after the iterable (FN-19).
    fn pack_comprehension_ahead(&mut self) -> bool {
        self.choose(Choice::PackComprehension, |parser| {
            parser.bump(); // `{`
            let errors = parser.errors;
            parser.nested(Context::PLAIN, Self::pack_comprehension_header);
            if parser.errors == errors && parser.at(Colon) {
                Verdict::Yes
            } else {
                Verdict::No
            }
        }) == Verdict::Yes
    }

    fn pack_comprehension_header(&mut self) {
        self.bump(); // `for`
        self.expect_name("an iteration name");
        if self.expect_word("in") {
            self.loop_iterable();
        }
    }

    fn pack_comprehension(&mut self) {
        self.start(PackComprehension);
        self.bump(); // `{`
        self.nested(Context::PLAIN, |parser| {
            parser.pack_comprehension_header();
            if parser.expect(Colon) {
                parser.expression();
            }
            parser.close(RBrace);
        });
        self.finish();
    }

    /// ```text
    /// eval_expression = "eval", [ operator_configuration ], run_target ;
    /// run_expression = "run", [ operator_configuration ], run_target ;
    /// ```
    ///
    /// The cursor is on the word. `kind` is the node it makes: an
    /// `EvalExpr` or a `RunExpr`, which holds the configuration, where
    /// one is written, and then the call.
    ///
    /// RUN-6: "A run statement in a test gives its run's configuration
    /// as an operator is given its own (EXPR-10), in braces after the
    /// word: `eval{start: a, end: b} call`." No call begins with a
    /// brace, so one after the word is the configuration, as the
    /// operator's is, with spaces before it or none.
    pub(crate) fn run_form(&mut self, kind: crate::kind::SyntaxKind) {
        self.start(kind);
        self.bump();
        if self.at(LBrace) && !self.cut() {
            self.configuration();
        }
        self.run_target();
        self.finish();
    }

    /// ```text
    /// run_target = ( IDENTIFIER | qualified_name ), [ generic_arguments ],
    ///              call_suffix ;
    /// ```
    ///
    /// The call an `eval` or a `run` takes (RUN-1, TST-5): a `CallExpr`
    /// of a name, or, with generic arguments written, a
    /// `TypedConstructor`, as any call of a generic function is. Where
    /// no call follows the word, `eval 7` or `eval target`, the token
    /// that stands there is reported (`syntax.expected_token`).
    fn run_target(&mut self) {
        if !self.goes_on("a call") {
            return;
        }
        if !self.at(Ident) {
            self.expected("a call");
            return;
        }
        // The name goes on to the `(` of its call, so no `::` before that
        // is a slice's.
        self.nested(self.context.within_slice_part(), Self::run_call);
    }

    /// The call that is the target of a run, with the cursor on its name.
    fn run_call(&mut self) {
        let mark = self.mark();
        // Where the name ends: after one token, or three when qualified.
        let qualified = self.qualified_ahead();
        let after = if qualified { 3 } else { 1 };
        // GEN-14: after the name of the function a target calls, `<`
        // opens its generic arguments: a target is a call, never a
        // comparison.
        let generic = self.nth(after) == Lt && !self.nl_at(after);
        if generic {
            self.name();
            self.called_generic_args();
        } else {
            self.start(NameExpr);
            self.name();
            self.finish();
        }
        self.call_suffix();
        self.wrap(mark, if generic { TypedConstructor } else { CallExpr });
    }

    // ---- Names and constructors ----

    /// `IDENTIFIER | qualified_name`, where
    /// `qualified_name = IDENTIFIER, "::", import_name ;`
    ///
    /// The cursor is on the identifier. A plain name is left as a bare
    /// token; a qualified one gets a node. Of `a::b` that is a slice in
    /// brackets (EXPR-35) the name is `a` alone.
    pub(crate) fn name(&mut self) {
        if self.nth(1) == ColonColon && !self.nl_at(1) && !self.slice_after_name() {
            self.start(QualifiedName);
            self.bump();
            self.bump();
            self.expect_name("a name");
            self.finish();
        } else {
            self.bump();
        }
    }

    /// A name in an expression, and what `<` after it begins:
    ///
    /// ```text
    /// typed_constructor = ( IDENTIFIER | qualified_name ), generic_arguments, "(", [ arguments ], ")" ;
    /// delta_constructor = "delta", "<", type, ">", "(", [ delta_arguments ], ")" ;
    /// ```
    fn name_expr(&mut self) {
        // Where the name ends: after one token, or three when qualified.
        let qualified = self.qualified_ahead();
        let after = if qualified { 3 } else { 1 };
        // GEN-14c: where an application would take the `>` of the list
        // around it, the `<` compares.
        let applies = self.no_generic_at != Some(self.position) && !self.compares_at(self.position);
        if self.nth(after) == Lt && !self.nl_at(after) && applies {
            let verdict = self.choose(Choice::Constructor, |parser| parser.probe_constructor());
            if verdict != Verdict::No {
                self.constructor(verdict);
                return;
            }
            // FN-17d: an adjacent `<...>` with no call after it is a
            // function reference wherever an expression stands, where
            // no operand follows the `>` for the comparison reading.
            // `scale<i64>` at the end of an expression has none.
            // GEN-14c: directly inside an angle list, its own closer
            // can follow a comparison such as Gate<1 + limit<4>.
            if !self.context.no_gt
                && self.adjacent_at(after)
                && self.choose(Choice::ReferenceOnly, Self::probe_reference_only) == Verdict::Yes
            {
                self.start(FunctionReference);
                self.name();
                self.generic_args();
                self.finish();
                return;
            }
        }
        self.start(NameExpr);
        self.name();
        self.finish();
    }

    /// The probe behind `name_expr`'s function reference: `name<...>`
    /// with no call and no operand after the closing `>` for a
    /// comparison to take (`scale<i64>` at the end of an expression).
    /// The constructor probe has already found no call.
    fn probe_reference_only(&mut self) -> Verdict {
        let errors = self.errors;
        self.name();
        let shape = self.generic_args_unchecked(false);
        if !shape.closed || self.errors != errors {
            return Verdict::No;
        }
        // LEX-27: leave calls to the constructor probe.
        if self.at(LParen) && !self.nl() {
            return Verdict::No;
        }
        // LEX-5: a comparison requires its right operand. Only a
        // blank line can separate it from the closing angle.
        if !self.cut() && can_start_expression(self.current()) {
            return Verdict::No;
        }
        Verdict::Yes
    }

    /// As [`Parser::name`], for the name of a type. A type is no value, so
    /// no slice begins at one: `xs[x is a::T]` has a qualified name whatever
    /// `a` is. `xs[x is T::2]` is a slice still, with no name after its
    /// `::` (EXPR-35, condition 9).
    pub(crate) fn type_name(&mut self) {
        if self.nth(2) == Ident {
            self.nested(self.context.within_slice_part(), Self::name);
        } else {
            self.name();
        }
    }

    /// Answers whether `name<...>(...)` starts at the cursor, and whether
    /// the same tokens also read as comparisons.
    ///
    /// GEN-14 decides by what the name is: after the name of a generic
    /// type, `<` opens generic arguments; after any other, it compares.
    /// Only the analyser knows what the name is. The parser can say which
    /// readings are possible:
    ///
    /// * `Box<i64>(7)`: `i64` is no expression, so only the constructor
    ///   reads. `Yes`.
    /// * `a < b`: no `>` and `(` follow, so only the comparison reads.
    ///   `No`.
    /// * `a<b>(c)` and `f(a<b, c>(d))`: both read. `Both`, and the
    ///   analyser selects one of the two trees.
    /// * `a < b > (c)`: the `(` stands apart from the `>`, so it is no
    ///   call's (LEX-27), and only the comparison reads. `No`.
    /// * `xs[a<b::c>(d)]`, with `b` no import alias: `a` may name a
    ///   generic constructor taking `b::c`, or a value beginning the
    ///   slice `a < b :: c > (d)` (EXPR-35, GEN-14). `Both` when
    ///   attached, `No` when spaced (`a < b::c > (d)`).
    fn probe_constructor(&mut self) -> Verdict {
        let start = self.position;
        let snapshot = self.snapshot();
        let first_report = self.report_count();
        let errors = self.errors;

        // The constructor reading: generic arguments that parse, then `(`.
        self.name();
        // LEX-27: a constructor's `<` touches its name and its `(` touches
        // the `>`. With a gap at either the tokens are no constructor,
        // where they read as comparisons: `a < b > (c)`. Where they do
        // not, the constructor was meant and `constructor` reports the
        // gap.
        let mut attached = self.adjacent_at(0);
        // LEX-27: a spaced `<` compares. Inside an angle list, trying it
        // as a constructor could take the enclosing `>` and its call
        // suffix, even though that `>` ends the comparison (GEN-14).
        if self.context.no_gt && !attached {
            return Verdict::No;
        }
        let open = self.position;
        let shape = self.generic_args_unchecked(true);
        if self.errors != errors || !shape.closed {
            return Verdict::No;
        }
        if self.call_configuration_at(0) {
            // EXPR-10: these entries belong to a call. They cannot be
            // the right operand of a comparison.
            return Verdict::Yes;
        }
        if !self.at(LParen) || self.nl() {
            return Verdict::No;
        }
        attached &= self.adjacent_at(0);
        let outer = self.position - 1;
        self.arg_list(ArgMode::Call);
        let end = self.position;

        // GEN-14.2, GEN-14c, LEX-27: the second `>(...)` can compare
        // the result of a shorter call. Keep both until the inner name
        // resolves. The outer name has its own comparison trial below.
        if attached && let Some((name, closer)) = self.shorter_call(open, outer) {
            self.rollback(&snapshot);
            let applications = self.applications.len();
            let stop = self.comparison_end.replace(end);
            let expression = self.mark();
            let primary = self.mark();
            let call = self.mark();
            self.name();
            self.start(GenericArgs);
            self.arguments_up_to(closer, Self::generic_entry);
            self.finish();
            self.call_suffix();
            self.wrap(call, TypedConstructor);
            let after_call = self.position;
            if after_call <= outer && self.errors == errors {
                // EXPR-1: keep the intervening operators on the call
                // result. Only the nested call itself guards the choice.
                self.postfix_tail(primary, false, None);
                self.binary_tail(expression, 1, false, false);
                if self.position == end && self.errors == errors {
                    self.retain_comparison(&snapshot, false, Some((name, after_call)));
                }
            }
            self.comparison_end = stop;
            self.applications.truncate(applications);
            self.rollback(&snapshot);
        }

        // The comparison reading of the same tokens, up to `end`. With one
        // generic argument it is one expression, `a<b>(c)` as `a < b >
        // (c)`. With more it is one expression for each, `a < b` and
        // `c > (d)`, which
        // needs commas to be separators where the name stands.
        let trailing_comma = shape.commas.len() == shape.count;
        if trailing_comma || (shape.count > 1 && !self.context.comma_list) {
            return Verdict::Yes;
        }
        self.rollback(&snapshot);
        // The name itself is read as a plain name this time.
        self.no_generic_at = Some(start);
        self.comparison_end = Some(end);
        // A later run of the same list can take commas of its own: in
        // `[a<b, c<d, e>(f)]` the comparison `a<b` stands before
        // `c<d, e>(f)`, which reads both ways itself.
        let mut split = false;
        loop {
            self.expression();
            if shape.commas.binary_search(&self.position).is_err() {
                break;
            }
            if self.errors != errors {
                return Verdict::Yes;
            }
            self.bump();
            split = true;
        }
        let mut slice_split = false;
        if self.position < end && self.at(ColonColon) && self.context.slice {
            // EXPR-35, condition 9; GEN-14: the constructor took `b::c`
            // for a qualified name inside `<...>` and this reading did
            // not. `xs[Box<nothing::T>(1)]` vs `xs[a<b::c>(d)]` turns on
            // whether the head names a generic declaration, so keep
            // `Both` when attached and retain the slice comparison trial.
            self.bump();
            self.slice_step(Self::expression);
            slice_split = true;
        }
        // Errors past `end` are in what follows, under either reading.
        let comparisons = self.position == end && !self.errors_between(first_report, end);
        match (attached, comparisons) {
            // EXPR-35, condition 7: directly in an assignment target's
            // brackets, expose a slice `::` to `place()` so `xs[a<b::c>(d)] = y`
            // keeps `syntax.expected_token` at `::` while non-splitting
            // generic index targets still parse as `Place::Local`.
            (true, true) if slice_split && self.context.place_slice => Verdict::No,
            (true, true) => {
                self.retain_comparison(&snapshot, split || slice_split, None);
                Verdict::Both
            }
            (false, true) => Verdict::No,
            (_, false) => Verdict::Yes,
        }
    }

    /// Parses `name<...>(...)` at the cursor, which `probe_constructor`
    /// has found there.
    fn constructor(&mut self, verdict: Verdict) {
        let start = self.position;
        let mark = self.mark();
        self.name();
        self.called_generic_args();
        self.note_application(start);
        self.call_suffix();
        let shorter = self.shorter_run(start);
        if verdict == Verdict::Both {
            self.undecided(start);
        }
        let kind = if verdict == Verdict::Both || shorter {
            UndecidedConstructor
        } else {
            TypedConstructor
        };
        self.wrap(mark, kind);
    }

    /// `delta_constructor = "delta", "<", type, ">", "(", [ delta_arguments ], ")" ;`
    ///
    /// The cursor is on `delta`. The word is reserved, so nothing here
    /// reads two ways: no name is called `delta`, and what follows it
    /// is its one type and its arguments.
    fn delta_constructor(&mut self) {
        self.start(DeltaConstructor);
        self.bump();
        if self.at(Lt) && !self.nl() {
            // LEX-27: `delta<...>`, not `delta <...>`.
            self.attached(Bracket::Generics);
            // One type, where a typed constructor has a list of
            // arguments. It is kept in the same kind of node.
            self.start(GenericArgs);
            self.bump();
            self.nested(Context::ANGLE, |parser| parser.type_());
            self.close_angle();
            self.finish();
        } else {
            self.expected("`<`");
        }
        if self.at(LParen) && !self.nl() {
            // LEX-27: a constructor's `(` touches what it follows.
            self.attached(Bracket::Call);
            self.arg_list(ArgMode::Delta);
        } else {
            self.expected("`(`");
        }
        self.finish();
    }

    /// FN-17: a name with generic arguments and no call, written as
    /// an entire argument or configuration entry. The closing delimiter,
    /// `close` or a comma, distinguishes it from a constructor or a
    /// comparison with an operand after the `>`.
    fn function_reference(&mut self, close: SyntaxKind) -> bool {
        if !self.at(Ident) {
            return false;
        }
        let qualified = self.qualified_ahead();
        let after = if qualified { 3 } else { 1 };
        if self.nth(after) != Lt || !self.adjacent_at(after) {
            return false;
        }
        let verdict = self.choose(Choice::FunctionReference, |parser| {
            let errors = parser.errors;
            parser.name();
            let shape = parser.generic_args_unchecked(false);
            if shape.closed
                && parser.errors == errors
                && (parser.current() == close || parser.at(Comma))
            {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        if verdict != Verdict::Yes {
            return false;
        }
        self.start(FunctionReference);
        self.name();
        self.generic_args();
        self.finish();
        true
    }

    // ---- Arguments ----

    /// ```text
    /// arguments = argument, { ",", argument }, [ "," ] ;
    /// argument = [ member_name, ":" ], expression | "...", expression ;
    /// delta_arguments = delta_argument, { ",", delta_argument }, [ "," ] ;
    /// delta_argument = member_name, ":", expression ;
    /// ```
    ///
    /// The cursor is on the `(`.
    pub(crate) fn arg_list(&mut self, mode: ArgMode) {
        self.start(ArgList);
        self.bump();
        // LEX-5: line breaks do not count inside parentheses.
        // TYPE-16: a comma in a delta must start another labelled entry.
        let context = if mode == ArgMode::Delta {
            Context::PLAIN
        } else {
            Context::LIST
        };
        self.nested(context, |parser| {
            let mut index = 0usize;
            parser.list(RParen, "an argument", true, |parser| {
                if mode == ArgMode::Call && parser.at(Ellipsis) {
                    // FN-19: a spread takes its own argument position.
                    parser.start(PackSpreadArg);
                    parser.bump();
                    parser.expression();
                    parser.finish();
                    return;
                }
                // LEX-9: `time` may label an argument.
                let labelled = parser.at_member_name() && parser.nth(1) == Colon;
                if !labelled && !can_start_expression(parser.current()) {
                    return;
                }
                parser.start(Arg);
                if labelled {
                    parser.bump();
                    parser.bump();
                } else if mode == ArgMode::Delta {
                    parser.expected("a named argument");
                }
                // SVC-3a item 3: `map(quotes{path: "venue.b"}, symbols)`.
                if mode != ArgMode::Call
                    || !(parser.interface_reference(RParen) || parser.function_reference(RParen))
                {
                    parser.expression();
                }
                parser.finish();
                index += 1;
            });
        });
        self.finish();
    }

    // ---- Parentheses and brackets ----

    /// ```text
    /// "(", expression, ")"
    /// tuple_literal = "(", expression, ",", [ expression, { ",", expression }, [ "," ] ], ")"
    ///               | "(", ")" ;
    /// ```
    ///
    /// EXPR-1: parentheses group; a tuple has a comma. `(a)` is `a`,
    /// `(a,)` a tuple of one. EXPR-8: `()` is the empty tuple, and needs
    /// no expression inside.
    fn paren_expr(&mut self) {
        let mark = self.mark();
        self.bump();
        // LEX-5: line breaks do not count inside parentheses.
        let kind = self.nested(Context::LIST, |parser| {
            if parser.at(RParen) {
                parser.close(RParen);
                return TupleExpr;
            }
            // `interface_reference` is a `primary_expr` (EXPR grammar),
            // so grouping keeps it: `map((quotes{path: "b"}), symbols)`
            // is SVC-3a item 3's argument. Where it may stand is SVC-3a's,
            // which the analyser checks.
            if !parser.interface_reference(RParen) {
                parser.expression();
            }
            if parser.eat(Comma) {
                parser.list(RParen, "an expression", true, |parser| {
                    if can_start_expression(parser.current()) {
                        parser.expression();
                    }
                });
                TupleExpr
            } else {
                parser.close(RParen);
                ParenExpr
            }
        });
        self.wrap(mark, kind);
    }

    /// ```text
    /// sequence_literal = "[", [ sequence_entries | loop_entries ], "]" ;
    /// loop_entries = "for", iteration_pattern, "in", iterable, ":", expression ;
    /// iteration_pattern = IDENTIFIER, [ ",", IDENTIFIER ] ;
    /// sequence_entries = sequence_values | sequence_pairs ;
    /// sequence_pair = sequence_item, ":", sequence_item ;
    /// sequence_item = expression | "_" ;
    /// ```
    ///
    /// EXPR-9: the entries are all values or all pairs. The first entry of
    /// the other form is reported; the tree keeps every entry as written.
    fn sequence_expr(&mut self) {
        let mark = self.mark();
        self.bump();
        // LEX-5: line breaks do not count inside brackets.
        let kind = self.nested(Context::LIST, |parser| {
            // EXPR-17: a list comprehension starts with `for` and gives
            // one expression for each item of its iterable. Its names are
            // a `for` statement's (CTRL-12): one, or two over a dictionary.
            if parser.eat(KwFor) {
                parser.context.comma_list = false;
                parser.expect_name("an iteration name");
                if parser.eat(Comma) {
                    parser.expect_name("an iteration name");
                }
                if parser.expect_word("in") {
                    parser.loop_iterable();
                }
                if parser.expect(Colon) {
                    parser.expression();
                }
                parser.close(RBracket);
                return ListComprehension;
            }
            // `Some(true)` once the first entry was a pair, `Some(false)`
            // once it was a value.
            let mut pairs: Option<bool> = None;
            let mut reported = false;
            parser.list(RBracket, "a value", true, |parser| {
                if !(parser.at(Placeholder) || can_start_expression(parser.current())) {
                    return;
                }
                let first_token = parser.position;
                let mark = parser.mark();
                parser.sequence_item();
                let pair = parser.eat(Colon);
                if pair {
                    parser.sequence_item();
                    parser.restrict_runs(mark, false);
                    parser.wrap(mark, SequencePair);
                }
                if pairs.is_none() {
                    pairs = Some(pair);
                } else if pairs != Some(pair) && !reported {
                    reported = true;
                    parser.error_behind(
                        first_token,
                        "a sequence holds values or pairs, not both",
                        "EXPR-9",
                    );
                }
            });
            SequenceExpr
        });
        self.wrap(mark, kind);
    }

    /// `sequence_item = expression | "_" ;`
    fn sequence_item(&mut self) {
        if self.at(Placeholder) {
            self.leaf(Hole);
        } else {
            self.expression();
        }
    }

    // ---- Functions and conditionals ----

    /// ```text
    /// function_expr = "fn", "(", [ lambda_parameters ], ")", [ "->", type ],
    ///     ( "=>", expression | block ) ;
    /// lambda_parameter = IDENTIFIER, [ ":", type ] ;
    /// ```
    ///
    /// With an arrow body the function takes in everything that follows
    /// it (FN-10); with a block body it ends at the `}`.
    fn function_expr(&mut self) {
        // CTRL-9 again: a block body is a brace in a condition.
        let in_condition = self.context.no_brace;
        self.start(FnExpr);
        self.bump();
        if self.at(LParen) && !self.cut() {
            // LEX-27: `fn(x)`, as `fn f(x)`.
            self.attached(Bracket::Parameters);
            self.start(ParamList);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.list(RParen, "a parameter", true, |parser| {
                    if !parser.at(Ident) {
                        return;
                    }
                    parser.start(LambdaParam);
                    parser.bump();
                    if parser.eat(Colon) {
                        parser.type_();
                    }
                    parser.finish();
                });
            });
            self.finish();
        } else {
            self.expected("`(`");
        }
        if self.at(Arrow) && !self.nl() {
            self.return_type();
        }
        if self.at(FatArrow) && !self.nl() {
            self.arrow_body();
        } else if self.at(LBrace) {
            if in_condition {
                self.braces_in_condition();
            }
            self.body_block();
        } else {
            self.expected("`=>` or `{`");
        }
        self.finish();
    }

    /// `if_expression = "if", expression, block, [ "else", ( block | if_expression ) ] ;`
    fn if_expr(&mut self) {
        if self.context.no_brace {
            self.braces_in_condition();
        }
        let mut start = self.header_start();
        // The braces of an `if` are its own, whatever encloses it.
        let context = Context {
            no_brace: false,
            ..self.context
        };
        self.nested(context, |parser| {
            // An `else if` is an `if` inside the `else` of the one before.
            // A long ladder of them is ordinary code, so it is parsed in a
            // loop, not by this function calling itself, and does not
            // count towards the nesting limit.
            let mut open = 0usize;
            loop {
                parser.start(IfExpr);
                open += 1;
                parser.bump();
                if parser.goes_on("a condition") {
                    // CTRL-9: the first `{` opens the body.
                    parser.subject();
                }
                parser.header_read(&mut start);
                parser.body_block();
                parser.block_read(&mut start);
                // LEX-5: the matching `else` may start a line.
                if !parser.at(KwElse) || parser.nl() || parser.field_after_default() {
                    break;
                }
                parser.bump();
                if !(parser.at(KwIf) && !parser.cut()) {
                    parser.header_read(&mut start);
                    parser.body_block();
                    parser.block_read(&mut start);
                    break;
                }
            }
            for _ in 0..open {
                parser.finish();
            }
        });
        self.drop_misread_header(&start, false);
    }

    /// CTRL-9: "An expression there that contains any other brace is
    /// parenthesized." Reported at an `if` or a block-bodied function
    /// that stands bare before the body of an `if`, `for`, `switch`,
    /// `when` or `while`.
    fn braces_in_condition(&mut self) {
        self.error(BRACE_BEFORE_BODY, "CTRL-9", None);
    }
}
