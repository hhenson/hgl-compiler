# Lexer

The lexer is context-free, lossless and total. The same text always gives
the same tokens. They cover the file exactly, comments and whitespace
included, and lexing never stops early.

The lexer takes the longest symbol whatever surrounds it (LEX-17).
When a numeric or temporal literal runs into an ASCII letter, digit or
`_`, the lexer reports the whole run as one malformed token (LEX-18).
A string ends at its closing quote, so `"x"next` gives a `Str` followed
by an `Ident`.

Five lexical rules need context and are left to the stage that has it.

| Rule | Left to | What the lexer keeps |
| --- | --- | --- |
| Significant line breaks (LEX-5, LEX-6) | parser | every line break as one `Newline` token, and a continued one inside a `LineContinuation` token (LEX-26) |
| A comment over several lines counts as a line break (LEX-21) | parser | the comment as one token with its text |
| Contextual names (LEX-9, LEX-10) | parser | `Ident` tokens with their text |
| Literal range under a minus (LEX-7) | analyser | `Minus` and the unsigned literal as separate tokens |
| Documentation attachment (SDOC-1) | parser | `DocComment` tokens |

The lexer settles a literal's shape. `hgl_lexer::literal` settles its value
and the rules that need arithmetic: integer and float range (LEX-7, LEX-20,
LEX-23), date, time and offset fields (LEX-11, LEX-19), zone names (LEX-12),
durations (LEX-13), tenors (LEX-28), and the contents of strings and text
blocks (LEX-24, LEX-25). Both read shapes through one private module, `shape`, so they agree
on where a literal ends. `lex` runs both, so whoever reads a file is told of a
literal with no value, such as `@2026-02-30`.

## Encoding

A source is read as bytes. One that is not well-formed UTF-8 gets one
diagnostic, at the first offending byte; nothing else is reported for that
file. One leading U+FEFF is dropped when the file is loaded, so offsets and
columns count from the character after it (LEX-16).

## Line breaks

A line break is LF, CRLF or CR. Each is one line break, they mean the same
everywhere, and a file may mix them (LEX-15).
`hgl_source::line_break_length` is the single definition. The line index,
the lexer and the diagnostic renderer all use it, and tests lex the whole
specification corpus under each form. CI runs the tests on Linux and macOS.
