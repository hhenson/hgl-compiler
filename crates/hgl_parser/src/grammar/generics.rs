//! Generic parameters and arguments, and `requires` clauses: the
//! generics-and-operators chapter.

use crate::grammar::{can_start_expression, can_start_type};
use crate::kind::SyntaxKind::*;
use crate::parser::{
    AngleList, Bracket, Choice, Comparing, Context, Parser, Snapshot, Verdict, WrittenName,
};

use super::expressions::ADDITIVE;

/// GEN-14c: the most names of one argument list that a trial takes to
/// compare because an application would leave the list without its `>`. More
/// of them are found from the tokens ([`Parser::list_closer`]).
const COMPARING_NAMES: usize = 16;

/// The most lists read inside one another, each in a later argument of the
/// one before, to find where the first ends. Each name of `COMPARING_NAMES`
/// takes one. A list whose `<` has a `>` of its own is nested as written,
/// and is read whatever the number.
const PENDING_LISTS: usize = COMPARING_NAMES + 1;

/// The most readings of one argument list tried to find its `>`.
const COMPARING_READINGS: usize = 16;

impl Parser<'_> {
    // ---- Parameters ----

    /// ```text
    /// generic_parameters = "<", generic_parameter, { ",", generic_parameter }, [ "," ], ">" ;
    /// generic_parameter = IDENTIFIER | "...", IDENTIFIER, [ cardinality ]
    ///                   | "const", IDENTIFIER, ":", value_type, [ "=", const_expression ] ;
    /// ```
    ///
    /// The cursor is on the `<`.
    pub(crate) fn generic_params(&mut self) {
        // LEX-27: `fn f<T>`, not `fn f <T>`.
        self.attached(Bracket::Generics);
        self.start(GenericParams);
        self.angle_list("a generic parameter", true, false, None, None, |parser| {
            if parser.at(Ellipsis) {
                parser.start(GenericParam);
                parser.bump();
                parser.expect_name("a name");
                // GEN-10: a cardinality follows the pack it bounds.
                if parser.at(LBrace) {
                    parser.cardinality();
                }
                parser.finish();
            } else if parser.at_word("const") && parser.nth(1) == Ident {
                // FN-5: `const` before a name is the modifier.
                parser.start(GenericParam);
                parser.bump();
                parser.bump();
                if parser.eat(Colon) {
                    parser.type_();
                } else {
                    parser.expected("`:`");
                }
                // GEN-2: "A generic value parameter of a function or a
                // candidate may have a default". Which declarations may
                // give one is the analyser's to say.
                if parser.at_assign() {
                    parser.eat_assign();
                    parser.expression();
                }
                parser.finish();
            } else if parser.at(Ident) {
                parser.leaf(GenericParam);
            }
        });
        self.finish();
    }

    /// `cardinality = "{", INTEGER_LITERAL, [ ":", ( INTEGER_LITERAL | "*" ) ], "}" ;`
    ///
    /// GEN-10: how many arguments a pack may hold. `{n}` is exactly n,
    /// `{n:*}` n or more, `{n:m}` from n to m. The cursor is on the `{`.
    pub(crate) fn cardinality(&mut self) {
        // LEX-27: `...T{2}`, not `...T {2}`.
        self.attached(Bracket::Cardinality);
        self.start(Cardinality);
        self.bump();
        // LEX-5: line breaks do not count inside these braces.
        self.nested(Context::PLAIN, |parser| {
            if !parser.eat(Int) {
                parser.expected("an integer");
            }
            if parser.eat(Colon) && !(parser.eat(Star) || parser.eat(Int)) {
                parser.expected("an integer or `*`");
            }
            parser.close(RBrace);
        });
        self.finish();
    }

    // ---- Arguments ----

    /// ```text
    /// generic_arguments = "<", generic_argument, { ",", generic_argument }, [ "," ], ">" ;
    /// generic_argument = type | const_expression | type_expansion ;
    /// ```
    ///
    /// The cursor is on the `<`.
    pub(crate) fn generic_args(&mut self) {
        // LEX-27: `Box<i64>`, not `Box <i64>`.
        self.attached(Bracket::Generics);
        self.generic_args_unchecked(false);
    }

    /// As [`Parser::generic_args`], for a list that a call follows.
    pub(crate) fn called_generic_args(&mut self) {
        self.attached(Bracket::Generics);
        self.generic_args_unchecked(true);
    }

    /// As [`Parser::generic_args`], without the report of a `<` that
    /// stands apart from its name. The probe that weighs a constructor
    /// against comparisons judges that gap itself. `called` says that the
    /// list is wanted only where a call follows it. The answer describes
    /// the list, for the caller that has to judge it (GEN-14).
    pub(crate) fn generic_args_unchecked(&mut self, called: bool) -> AngleList {
        self.start(GenericArgs);
        let shape = self.argument_list(called, Self::generic_entry);
        self.finish();
        shape
    }

    /// GEN-10, GEN-14: one argument under either choice of closer.
    pub(super) fn generic_entry(&mut self) {
        // GEN-10, GEN-29: an expansion is always a type argument.
        // GEN-8 materialization arguments omit this alternative.
        if self.at(Ellipsis) {
            self.type_expansion();
        } else {
            self.type_or_value_argument();
        }
    }

    /// Reads the arguments of a list, with the cursor on its `<`.
    ///
    /// GEN-14c: the first `>` closes a list, and GEN-14 opens another list
    /// inside it only after a generic name. The parser does not know which
    /// names are generic. It takes each attached `<` in the list for an
    /// opening one. Where the list then has no `>` left, or no call after
    /// it though one is wanted (`called`), one of those names was a value:
    /// `limit` in `flagged<limit<3>()`. Its `<` compares, its `>` closes
    /// this list, and its arguments are arguments of this list.
    ///
    /// Where a call directly follows (LEX-27), the tokens tell which names
    /// those are ([`Parser::list_closer`]). The rest is read by trial
    /// first: a type, whose list nothing has to follow, and a call whose
    /// `(` stands apart, which is reported if nothing else reads. A type's
    /// list that no trial reads is then asked of the tokens too.
    pub(crate) fn argument_list(&mut self, called: bool, entry: fn(&mut Self)) -> AngleList {
        let open = self.position;
        let applications = self.applications.len();
        // A comma can follow the call in a list of expressions, and in the
        // argument list around it.
        let separates = self.context.comma_list || self.context.no_gt;
        if called && let Some(closer) = self.list_closer(true, separates, entry) {
            let shape = self.arguments_up_to(closer, entry);
            self.applications.truncate(applications);
            return shape;
        }
        let key = (open, called, separates);
        let before = self.snapshot();
        let errors = self.errors;
        let kept = self.argument_lists.get(&key).copied();
        let known = kept.and_then(|kept| self.still_holds(kept));
        let limited = self.limited;
        if self.probing > 0 && self.pending_lists > PENDING_LISTS && !self.at_paired_angle() {
            self.limited += 1;
            self.expected("`>`");
            return AngleList::default();
        }
        let mut shape = self.arguments(known.flatten(), entry);
        let mut unclosed_after = None;
        let mut names: Vec<usize> = self
            .applications
            .drain(applications..)
            .filter(|&(list, _)| list == open)
            .map(|(_, name)| name)
            .collect();
        if known.is_none() {
            let mut compares = None;
            if !self.list_reads(&shape, errors, called) && !names.is_empty() {
                names.sort_unstable();
                names.dedup();
                if !separates {
                    // The list ends in its last entry: no comma may follow.
                    let last = shape.commas.last().copied().unwrap_or(0);
                    names.sort_by_key(|&name| (name < last, name));
                }
                self.probing += 1;
                self.last_error_at = None;
                compares = self.comparing_names(&before, &names, called, entry);
                self.probing -= 1;
                self.rollback(&before);
                let own = self.name_at(self.name_start(open));
                if names.iter().any(|&name| self.applies_in(name, own, called)) {
                    unclosed_after = Some(own);
                }
                shape = self.arguments(compares, entry);
                self.applications.truncate(applications);
            }
            let kept = self.keep(compares, limited);
            self.argument_lists.insert(key, kept);
        }
        if !called && !self.list_reads(&shape, errors, false) {
            let end = std::mem::replace(&mut self.position, open);
            let closer = self.list_closer(false, separates, entry);
            self.position = end;
            if let Some(closer) = closer {
                self.rollback(&before);
                let shape = self.arguments_up_to(closer, entry);
                self.applications.truncate(applications);
                return shape;
            }
        }
        // Where the bound stopped it, nothing is known of what follows.
        if !shape.closed && self.limited == limited {
            let starts = shape.starts.iter().map(|&start| (start, unclosed_after));
            self.unclosed_from.extend(starts);
        }
        shape
    }

    /// One reading of the list at the cursor, in which the names of
    /// `compares` open no list.
    fn arguments(&mut self, compares: Option<usize>, entry: fn(&mut Self)) -> AngleList {
        self.angle_list("a type or a value", true, true, compares, None, entry)
    }

    /// The reading of the list at the cursor that the `>` at `closer`
    /// closes ([`Context::closes`]).
    pub(super) fn arguments_up_to(&mut self, closer: usize, entry: fn(&mut Self)) -> AngleList {
        self.angle_list("a type or a value", true, true, None, Some(closer), entry)
    }

    /// True when a list that has just been read is whole, and a call
    /// follows it where one is wanted.
    fn list_reads(&self, shape: &AngleList, errors: usize, called: bool) -> bool {
        shape.closed
            && self.errors == errors
            && (!called || self.at(LParen) && !self.nl() || self.call_configuration_at(0))
    }

    /// GEN-14c: the names of the list at `before` that have to compare for
    /// it to be read whole. `names` are those applied in it, in the order
    /// to try them: the first one whose `>` can close the list does.
    fn comparing_names(
        &mut self,
        before: &Snapshot,
        names: &[usize],
        called: bool,
        entry: fn(&mut Self),
    ) -> Option<usize> {
        self.rollback(before);
        let open = self.position;
        let errors = self.errors;
        let mut readings = 0;
        for &name in names {
            let Some(compares) = self.comparing_from(name, open, called) else {
                continue;
            };
            // `count<i64>(3)` cannot compare: `i64` is no expression. This
            // reads one argument only, so that a long list of applications
            // is not read once for each.
            self.position = name;
            let context = Context {
                angle: Some(open),
                compares: Some(compares),
                ..Context::ANGLE
            };
            self.nested(context, Self::expression);
            let ends = self.errors == errors && (self.at(Comma) || self.at(Gt));
            self.rollback(before);
            if !ends {
                continue;
            }
            let shape = self.arguments(Some(compares), entry);
            let reads = self.list_reads(&shape, errors, called);
            self.rollback(before);
            if reads {
                return Some(compares);
            }
            readings += 1;
            if readings == COMPARING_READINGS {
                break;
            }
        }
        None
    }

    /// The names that compare in the list at `open` when `name` does: it,
    /// and those that compare in the list it would have opened, whose
    /// arguments this list takes over. None where one of them is the name
    /// before `open`, which is a generic one if this is a list at all, and
    /// where they are too many.
    fn comparing_from(&mut self, name: usize, open: usize, called: bool) -> Option<usize> {
        let own = self.name_at(self.name_start(open));
        if self.applies_in(name, own, called) {
            return None;
        }
        let rest = self.comparing_after(name, called);
        if self.comparing_names_from(rest).count() >= COMPARING_NAMES {
            return None;
        }
        let entry = Comparing { name, rest };
        let next = self.comparing.len();
        let index = *self.comparing_index.entry(entry).or_insert(next);
        if index == next {
            self.comparing.push(entry);
        }
        Some(index)
    }

    /// The names that compare in the list that `name` opens.
    fn comparing_after(&self, name: usize, called: bool) -> Option<usize> {
        let list = self.name_end(name);
        [called, !called]
            .into_iter()
            .find_map(|called| self.argument_lists.get(&(list, called, true)))
            .and_then(|kept| kept.answer)
    }

    /// True when `name`, or one that compares with it, is written as `own`.
    fn applies_in(&self, name: usize, own: WrittenName<'_>, called: bool) -> bool {
        self.name_at(name) == own
            || self
                .comparing_names_from(self.comparing_after(name, called))
                .any(|name| self.name_at(name) == own)
    }

    /// The names of the list `first` of [`Parser::comparing`].
    fn comparing_names_from(&self, first: Option<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(first, |&index| self.comparing[index].rest)
            .map(|index| self.comparing[index].name)
    }

    /// The part of [`Context::compares`] from the cursor on.
    pub(crate) fn comparing_from_here(&self) -> Option<usize> {
        std::iter::successors(self.context.compares, |&index| self.comparing[index].rest)
            .find(|&index| self.comparing[index].name >= self.position)
    }

    /// GEN-14c: true when the `<` after the name that starts at `name`
    /// compares in the argument list being read.
    pub(crate) fn compares_at(&self, name: usize) -> bool {
        self.compares_before_closer(name)
            || self
                .comparing_names_from(self.context.compares)
                .any(|compares| compares == name)
    }

    /// Notes that the name at `name` was applied, for the argument list
    /// that it stands directly in ([`Parser::argument_list`]).
    pub(crate) fn note_application(&mut self, name: usize) {
        if let Some(list) = self.context.angle {
            self.applications.push((list, name));
        }
    }

    /// The `type | const_expression` alternatives shared with `instantiate`.
    ///
    /// Parses nothing when neither can start at the cursor.
    fn type_or_value_argument(&mut self) {
        let kind = self.current();
        if !(can_start_type(kind) || can_start_expression(kind)) {
            return;
        }
        if self.at_bare_pack_member() {
            self.expression();
            return;
        }
        let verdict = self.choose(Choice::GenericArgument, |parser| {
            let snapshot = parser.snapshot();
            let errors = parser.errors;
            let ends_argument = |parser: &Self| parser.at(Comma) || parser.at(Gt);

            // LEX-10, GEN-3d, GEN-14a: outside requires, prefer a complete
            // call over the contextual type reading of strip_null(name).
            let prefer_call = !parser.context.in_requires
                && parser.at_word("strip_null")
                && parser.nth(1) == LParen;
            parser.key_type();
            let type_clean = parser.errors == errors;
            let type_end = parser.position;
            if type_clean && ends_argument(parser) && !prefer_call {
                return Verdict::Yes;
            }
            parser.rollback(&snapshot);

            parser.expression();
            let expression_clean = parser.errors == errors;
            let expression_end = parser.position;
            if expression_clean && ends_argument(parser) {
                // `Size<N + 1>`, and `Size<N >= 3>`, where `N` alone is a
                // type that the list does not end after.
                return Verdict::No;
            }
            // No complete expression. Fall back to a clean type:
            // in `x: list<i64>= value` it leaves the `>=` to be reported
            // as what it is (LEX-17). A clean expression that goes on where
            // the type stops goes before it: `g<i64>(3) + limit<3>()`, whose
            // last `<` may have to compare (`argument_list`).
            let goes_on = expression_end > type_end;
            if type_clean && !(expression_clean && goes_on) {
                Verdict::Yes
            } else if expression_clean || expression_end >= type_end {
                Verdict::No
            } else {
                Verdict::Yes
            }
        });
        if verdict == Verdict::Yes {
            self.key_type();
        } else {
            self.expression();
        }
    }

    /// `materialization_argument = type | const_expression | "_" ;`
    ///
    /// GEN-8: in an `instantiate` declaration, `_` keeps a generic
    /// parameter open.
    pub(crate) fn materialization_argument(&mut self) {
        if self.at(Placeholder) {
            self.leaf(Hole);
        } else {
            self.type_or_value_argument();
        }
    }

    // ---- Constraints ----

    /// `requires_clause = "requires", constraint_expression ;`
    pub(crate) fn requires_clause(&mut self) {
        self.start(RequiresClause);
        self.bump();
        if self.goes_on("a constraint") {
            let context = Context {
                in_requires: true,
                ..self.context
            };
            self.nested(context, Self::constraint);
        }
        self.finish();
    }

    /// ```text
    /// constraint_expression = constraint_or ;
    /// constraint_or = constraint_and, { "||", constraint_and } ;
    /// constraint_and = constraint_term, { "&&", constraint_term } ;
    /// ```
    ///
    /// GEN-15: negation binds tightest, then conjunction, then
    /// disjunction. Each level calls the tighter one for its operands.
    fn constraint(&mut self) {
        let mark = self.mark();
        self.constraint_and();
        while self.at(PipePipe) && !self.nl() {
            self.bump();
            self.constraint_and();
            self.wrap(mark, ConstraintBinary);
        }
    }

    /// `constraint_and = constraint_term, { "&&", constraint_term } ;`
    fn constraint_and(&mut self) {
        let mark = self.mark();
        self.constraint_term();
        while self.at(AmpAmp) && !self.nl() {
            self.bump();
            self.constraint_term();
            self.wrap(mark, ConstraintBinary);
        }
    }

    /// ```text
    /// constraint_term = "!", constraint_term
    ///                 | "(", constraint_expression, ")"
    ///                 | constraint_relation
    ///                 | constraint_call
    ///                 | IDENTIFIER
    ///                 | ( "each" | "any" ), IDENTIFIER, "in", constraint_operand, "{", constraint_expression, "}" ;
    /// constraint_relation = constraint_operand, ( "==" | "!=" | "in" | "is" ), constraint_operand ;
    /// ```
    fn constraint_term(&mut self) {
        if !self.goes_on("a constraint") || !self.enter() {
            return;
        }
        if self.at(Bang) {
            self.start(ConstraintNot);
            self.bump();
            self.constraint_term();
            self.finish();
        } else if (self.at_word("each") || self.at(KwAny))
            && self.nth(1) == Ident
            && self.nth_word(2, "in")
            && !self.cut_at(1)
            && !self.cut_at(2)
        {
            // GEN-10: `any` is a quantifier only before a name and `in`;
            // elsewhere it remains an ordinary scalar type.
            self.start(if self.at(KwAny) {
                ConstraintAny
            } else {
                ConstraintEach
            });
            self.bump();
            self.bump();
            self.bump();
            self.constraint_operand();
            if self.eat(LBrace) {
                // LEX-5: line breaks do not count inside these braces.
                self.nested(Context::PLAIN, |parser| {
                    parser.constraint();
                    parser.close(RBrace);
                });
            } else {
                self.expected("`{`");
            }
            self.finish();
        } else if self.is_relation() {
            self.start(ConstraintRelation);
            self.constraint_operand();
            // LEX-5: a category follows the same continuation rule as an operand.
            let category_allowed = self.at_word("in") && !self.cut_at(1);
            self.bump();
            if category_allowed && matches!(self.current(), KwStruct | KwEnum) {
                // GEN-3: category keywords are no types or values, and
                // are admitted only on this side of a membership.
                self.leaf(ConstraintCategory);
            } else if category_allowed
                && self.at(KwAbstract)
                && self.nth(1) == KwStruct
                && !self.cut_at(1)
            {
                // GEN-3: `abstract struct` is the category of the
                // abstract structs. Both keywords must be joined under LEX-5.
                self.start(ConstraintCategory);
                self.bump();
                self.bump();
                self.finish();
            } else {
                self.constraint_operand();
            }
            self.finish();
        } else if self.at(LParen) {
            self.start(ConstraintParen);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.constraint();
                parser.close(RParen);
            });
            self.finish();
        } else if self.at(Ident) {
            if matches!(self.nth(1), LParen | ColonColon) || self.constraint_options_ahead(1) {
                self.constraint_call();
            } else {
                // GEN-3: a bool generic value is itself a constraint term.
                self.leaf(ConstraintValue);
            }
        } else {
            self.expected("a constraint");
        }
        self.leave();
    }

    /// True when a relation starts at the cursor: an operand, then `==`,
    /// `!=`, `in` or `is`.
    ///
    /// A relation, a call and a parenthesised constraint can all begin
    /// with the same tokens (`f(T) == 1`, `f(T)`), so the operand is read
    /// and taken back to see what follows it.
    fn is_relation(&mut self) -> bool {
        let verdict = self.choose(Choice::Relation, |parser| {
            let errors = parser.errors;
            parser.constraint_operand();
            // An operand alone is no constraint, so the constraint is
            // incomplete here and one line break is ignored (LEX-5).
            let relates =
                (parser.at(EqEq) || parser.at(BangEq) || parser.at(KwIs) || parser.at_word("in"))
                    && !parser.cut();
            if parser.errors == errors && relates {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        verdict == Verdict::Yes
    }

    /// True when the token `n` ahead is a `{` that opens the options of a
    /// constraint call: a `(` directly follows its `}` (GEN-16h, LEX-27).
    /// Any other opens what follows the `requires`, as the body does in
    /// `requires stable { return 1 }`.
    fn constraint_options_ahead(&self, n: usize) -> bool {
        !self.nl_at(n)
            && self
                .matching_brace(n)
                .is_some_and(|close| self.nth(close + 1) == LParen && self.suffix_at(close + 1))
    }

    /// ```text
    /// constraint_options = "{", constraint_option, { ",", constraint_option }, [ "," ], "}" ;
    /// constraint_option = member_name, ":", ( type | additive_expr ) ;
    /// ```
    ///
    /// GEN-16h: written as a call's braces are (EXPR-10), so the tree has
    /// the same nodes. Each option is given a type or a constant. The
    /// cursor is on the `{`.
    fn constraint_options(&mut self) {
        self.start(OperatorConfig);
        self.bump();
        // LEX-5: line breaks do not count inside a configuration.
        self.nested(Context::PLAIN, |parser| {
            if parser.at(RBrace) {
                parser.expected("an option");
            }
            parser.list(RBrace, "an option", true, |parser| {
                if !(parser.at_member_name() && parser.nth(1) == Colon) {
                    return;
                }
                parser.start(ConfigArg);
                parser.bump();
                parser.bump();
                if parser.at(LBrace) {
                    // `constraint_set` is an operand, and no option's.
                    parser.expected("a type or a value");
                } else {
                    parser.constraint_operand();
                }
                parser.finish();
            });
        });
        self.finish();
    }

    /// ```text
    /// constraint_call = ( IDENTIFIER | qualified_name ), [ constraint_options ],
    ///     "(", [ constraint_argument, { ",", constraint_argument } ], ")", [ "->", type ] ;
    /// ```
    ///
    /// GEN-16: one form for every constraint call, with optional options
    /// and an optional result arrow. The cursor is on the identifier.
    fn constraint_call(&mut self) {
        self.start(ConstraintCall);
        self.name();
        if self.constraint_options_ahead(0) {
            self.constraint_options();
        }
        // LEX-27: a constraint call is a call.
        if self.at(LParen) && self.suffix_at(0) {
            self.attached(Bracket::Call);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.list(
                    RParen,
                    "a type or a value",
                    false,
                    Self::constraint_argument,
                );
            });
        } else {
            self.expected("`==`, `in`, `is` or `(`");
        }
        // LEX-5: a blank line separates the optional result from the call.
        if self.at(Arrow) && !self.nl() {
            self.return_type();
        }
        self.finish();
    }

    /// ```text
    /// constraint_argument = [ "var" | "const" ], constraint_operand ;
    /// ```
    ///
    /// GEN-16g: a modifier asks how the candidate takes the argument. Only
    /// an argument with one has a node of its own, around its operand.
    fn constraint_argument(&mut self) {
        // LEX-9: `const` is a modifier only before an operand. In
        // `f(const)`, `f(const + 1)`, `f(const(x))` and
        // `f(const{by: 1}(x))` it is a name.
        let next = self.nth(1);
        let constant = self.at_word("const")
            && (can_start_type(next) || can_start_expression(next))
            && !matches!(next, LParen | LBracket | Dot | Minus | KwFn)
            && !self.call_configuration_at(1);
        if !self.at(KwVar) && !constant {
            self.constraint_operand();
            return;
        }
        self.start(ConstraintArg);
        self.bump();
        self.constraint_operand();
        self.finish();
    }

    /// ```text
    /// constraint_operand = type | additive_expr | constraint_set ;
    /// constraint_set = "{", constraint_operand, { ",", constraint_operand }, [ "," ], "}" ;
    /// ```
    ///
    /// Parses nothing, with a report, when no operand starts at the
    /// cursor: every place an operand goes requires one.
    fn constraint_operand(&mut self) {
        // LEX-5: an operand is always required, and nothing required is
        // taken across a blank line.
        if !self.goes_on("a type or a value") {
            return;
        }
        // A set may hold sets; `enter` bounds that nesting.
        if self.at(LBrace) && !self.block_operand_continues() && self.enter() {
            self.start(ConstraintSet);
            self.bump();
            // LEX-5: line breaks do not count inside a constraint set.
            self.nested(Context::PLAIN, |parser| {
                if parser.at(RBrace) {
                    parser.expected("a type or a value");
                }
                parser.list(RBrace, "a type or a value", true, |parser| {
                    parser.constraint_operand();
                });
            });
            self.finish();
            self.leave();
            return;
        }
        let kind = self.current();
        if !(can_start_type(kind) || can_start_expression(kind)) {
            self.expected("a type or a value");
            return;
        }
        if self.at_bare_pack_member() {
            let start = self.mark();
            self.binary_expr(ADDITIVE);
            self.restrict_runs(start, true);
            return;
        }
        // A name is a type and an expression both. It is read as a type
        // unless what follows shows it is the start of a longer
        // expression: `N + 1`, `type(T)`, `sizes[0]`.
        let verdict = self.choose(Choice::Operand, |parser| {
            let errors = parser.errors;
            parser.type_();
            let goes_on = matches!(
                parser.current(),
                LParen | LBracket | Dot | Plus | Minus | Star | Slash | SlashSlash | Percent
            );
            if parser.errors == errors && !goes_on && !parser.call_configuration_at(0) {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        if verdict == Verdict::Yes {
            self.type_();
        } else {
            let start = self.mark();
            self.binary_expr(ADDITIVE);
            self.restrict_runs(start, true);
        }
    }

    /// GEN-3, CTRL-10: a postfix suffix or arithmetic operator after
    /// the brace continues an additive expression.
    fn block_operand_continues(&self) -> bool {
        self.matching_brace(0).is_some_and(|close| {
            let next = close + 1;
            self.postfix_kind_at(next).is_some()
                || !self.nl_at(next)
                    && super::expressions::binary_tier(self.nth(next))
                        .is_some_and(|tier| tier >= ADDITIVE)
        })
    }
}
