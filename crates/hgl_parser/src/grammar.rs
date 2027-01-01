//! The grammar: one function for each production of the specification.
//!
//! Every function here is a method on [`crate::parser::Parser`] and is
//! named after the production it parses, which its doc comment quotes in
//! the specification's notation. The modules follow the specification's
//! chapters:
//!
//! * `items`: files and declarations;
//! * `types`: types;
//! * `generics`: generic parameters and arguments, `requires` clauses;
//! * `closers`: which `>` closes an argument list that a call follows;
//! * `expressions`: expressions;
//! * `statements`: blocks and statements;
//! * `services`: interfaces, adaptors and `bind`.
//!
//! Three habits are common to all of them:
//!
//! * A function that parses an optional thing leaves the cursor where it
//!   was when the thing is absent, and reports nothing. Its caller decides
//!   whether absence is an error.
//! * A token whose kind has just been checked is taken with `bump`. A
//!   token the grammar needs next is taken with `eat` or `expect`, which
//!   reach across one line break and not across a blank line (LEX-5).
//!   Where what has been parsed could be all there is, the function asks
//!   `nl` before going on.
//! * After an error, parsing goes on with what is there. Later stages can
//!   rely on a node's kind, never on a node being complete.

pub(crate) mod closers;
pub(crate) mod expressions;
mod generics;
mod items;
mod services;
mod statements;
mod types;

use crate::kind::SyntaxKind;

/// True for a node whose list may end in a comma: `[a, b,]`, but not the
/// arguments of a constraint call, `ok(A, B)`. A node with two lists, as
/// `properties<i64> { associative }`, is asked about the one in braces.
///
/// A comma can still change the reading: `(a)` is `a`, and `(a,)` a tuple.
/// In an [`SyntaxKind::UndecidedConstructor`] it settles that `a<b>(c)`
/// constructs (GEN-14).
pub fn allows_last_comma(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::ArgList
            | SyntaxKind::ConfigParamList
            | SyntaxKind::ConstraintSet
            | SyntaxKind::EnumDecl
            | SyntaxKind::ErrorCodesDecl
            | SyntaxKind::GenericArgs
            | SyntaxKind::GenericParams
            | SyntaxKind::ImportSet
            | SyntaxKind::KeyedExpr
            | SyntaxKind::KeyedType
            | SyntaxKind::OperatorConfig
            | SyntaxKind::OperatorProperties
            | SyntaxKind::ParamList
            | SyntaxKind::SequenceExpr
            | SyntaxKind::SetExpr
            | SyntaxKind::TupleExpr
    )
}

/// True for a token that can begin an expression.
///
/// `str`, `bytes` and `any` begin none (LEX-10). They are here so that
/// `str(value)` is read, and reported, where an expression is due.
pub(crate) fn can_start_expression(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Int
            | SyntaxKind::Float
            | SyntaxKind::Str
            | SyntaxKind::Duration
            | SyntaxKind::Tenor
            | SyntaxKind::Temporal
            | SyntaxKind::KwTrue
            | SyntaxKind::KwFalse
            | SyntaxKind::KwNull
            | SyntaxKind::Ident
            | SyntaxKind::KwStr
            | SyntaxKind::KwBytes
            | SyntaxKind::KwAny
            | SyntaxKind::KwDelta
            | SyntaxKind::KwError
            | SyntaxKind::Dot
            | SyntaxKind::LParen
            | SyntaxKind::LBracket
            | SyntaxKind::LBrace
            | SyntaxKind::KwFn
            | SyntaxKind::KwIf
            | SyntaxKind::KwEval
            | SyntaxKind::KwRun
            | SyntaxKind::Minus
            | SyntaxKind::Bang
    )
}

/// True for a token that can begin a declaration or a statement.
///
/// LEX-5: after one line break, such a token begins a new declaration or
/// statement; any other token continues the line before. A name counts,
/// whatever it spells, since a statement can begin with a name. So do
/// `!`, which begins an expression, and `(`, `[` and `{`.
///
/// `-` does not, though it too begins an expression: "`-` at the start of
/// a line is the binary operator: a statement that began with it would
/// have no effect" (owner decision, 2026-11-14). Nor does `.`: at the
/// start of a line it reaches into what the line before ended with. Only
/// as the first statement of its block, with no line before to reach
/// into, is `.member` (TYPE-7) an expression (owner decision,
/// 2026-11-15); the block parser reads that one itself.
pub(crate) fn can_begin(kind: SyntaxKind) -> bool {
    (can_start_expression(kind) && kind != SyntaxKind::Minus && kind != SyntaxKind::Dot)
        || is_list_recovery_keyword(kind)
        || kind == SyntaxKind::At
}

/// Reserved words that start a statement other than an expression.
fn is_statement_keyword(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KwLet
            | SyntaxKind::KwVar
            | SyntaxKind::KwReturn
            | SyntaxKind::KwState
            | SyntaxKind::KwCache
            | SyntaxKind::KwInject
            | SyntaxKind::KwStart
            | SyntaxKind::KwStop
            | SyntaxKind::KwWhen
            | SyntaxKind::KwWhile
            | SyntaxKind::KwFor
            | SyntaxKind::KwYield
            | SyntaxKind::KwSwitch
            | SyntaxKind::KwAssert
    )
}

/// True for a reserved word that can start a statement or declaration
/// (LEX-5) and stops list recovery after a line break. This is a heuristic.
/// Even `return` and `when` can be argument labels (LEX-9).
pub(crate) fn is_list_recovery_keyword(kind: SyntaxKind) -> bool {
    is_statement_keyword(kind)
        || matches!(
            kind,
            SyntaxKind::KwModule
                | SyntaxKind::KwUse
                | SyntaxKind::KwExport
                | SyntaxKind::KwImpl
                | SyntaxKind::KwStruct
                | SyntaxKind::KwAbstract
                | SyntaxKind::KwEnum
                | SyntaxKind::KwOperator
                | SyntaxKind::KwInstantiate
                | SyntaxKind::KwTest
        )
}

/// True for a reserved word that names a scalar type.
pub(crate) fn is_scalar_type(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KwBool
            | SyntaxKind::KwI64
            | SyntaxKind::KwF64
            | SyntaxKind::KwStr
            | SyntaxKind::KwBytes
            | SyntaxKind::KwAny
            | SyntaxKind::KwDate
            | SyntaxKind::KwTime
            | SyntaxKind::KwDatetime
            | SyntaxKind::KwDuration
            | SyntaxKind::KwTenor
            | SyntaxKind::KwCivilDatetime
            | SyntaxKind::KwTimezone
            | SyntaxKind::KwZonedDatetime
            | SyntaxKind::KwZonedTime
    )
}

/// True for the reserved word of a built-in type that is not a scalar:
/// `list`, `signal` and the rest.
pub(crate) fn is_built_in_type(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KwAtomic
            | SyntaxKind::KwTuple
            | SyntaxKind::KwList
            | SyntaxKind::KwSet
            | SyntaxKind::KwDict
            | SyntaxKind::KwRollingWindow
            | SyntaxKind::KwResult
            | SyntaxKind::KwSignal
            | SyntaxKind::KwEndpoint
            | SyntaxKind::KwDelta
            | SyntaxKind::KwError
    )
}

/// True for a hard reserved word: a keyword token of the lexer.
pub(crate) fn is_reserved_word(kind: SyntaxKind) -> bool {
    // The lexer's table lists every reserved word with its token kind.
    hgl_lexer::TokenKind::KEYWORDS
        .iter()
        .any(|&(_, word)| SyntaxKind::from(word) == kind)
}

/// True for a token that can begin a type.
pub(crate) fn can_start_type(kind: SyntaxKind) -> bool {
    kind == SyntaxKind::Ident || is_scalar_type(kind) || is_built_in_type(kind)
}
