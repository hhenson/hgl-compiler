# Source text

`source-text.md`

## LEX-1

lexer: done

- Identifier form; reserved words and the lone `_` are their own token kinds

## LEX-2

lexer: done

- String tokens; unknown escape, unclosed string and unclosed comment rejected

## LEX-3

lexer: done

- Line and block comments are tokens; `//` is a symbol

## LEX-4

parser: done

- Braces delimit blocks; indentation ignored; `;` only in native hook markers

## LEX-5

parser: done

- A line break is ignored in a list, in an incomplete statement, and before a token that cannot begin one; two or more always separate
- One line break may precede a keyword field’s separator after a default, or the options of a file-level `bind` (LEX-9, SVC-20).
- Membership continues after `in` across one break. A break before it needs a list context or explicit continuation, even in an incomplete header (EXPR-21, GEN-17, LEX-26).
- An inject name and a constraint call’s result arrow can continue across one line break.
- A body's opening brace may follow its incomplete header across one line break. A brace after a complete statement begins a separate statement.
- A statement beginning with `switch` and an `assert raises(...)` both take their opening brace on the header's line or the next.

## LEX-6

parser: done

- Two ordinary statements on one line are rejected. A switch label may follow a bare `return` on the same line (CTRL-6, #3464). An inject list continues after a comma.

## LEX-7

lexer: done

- Minus is its own token; integer and float literals checked against i64 and f64

analyser: done

- 2^63 is an integer only directly under a minus. Pack cardinality bounds use the positive i64 range, including zero. Enum numbers admit the signed minimum.

## LEX-8

lexer: done

- `>` never joined to `>`; digits then letters are one duration or tenor candidate; exponent forms

## LEX-9

parser: done

- Any word of identifier form, reserved words included, as member name and argument label; `const` as modifier or name by position

## LEX-10

parser: partial

- `in` between operands means membership (EXPR-21). Only `arg_keys(Ps)` with one identifier after `in` denotes pack keys (GEN-17). A bare `arg_keys` or a call with zero or multiple arguments can supply the collection.
- `dispatch` and `mesh` introduce a name, including after `export`. At file scope one line break may precede the name. In a named test it must follow on the same line.
- Inside a switch arm, `case` can start an assignment or call. A complete label ends the arm. The parser also recovers a missing colon when a value like `2` in `case 2` cannot continue a statement (CTRL-6).
- `restart` names the single option of `capture` (ERR-8). Elsewhere it remains an identifier.
- `Type` stays an identifier in value, callable, parameter and member names; TYPE-18 reserves it in type names.
- Contextual names take their meaning by position; `error(...)` is a constructor. `str(value)`, `bytes(value)` and `any(value)` are no expressions: each is `syntax.expected_token`, once, and a note gives `convert<str>(value)` or `convert<bytes>(value)` for the first two (`grammar/expressions.rs`, tested in `tests/rules.rs`)
- `run` is a hard reserved word, as `eval` is, and names nothing. The contextual `without` awaits #366.
- `switch` and `raises` are hard reserved words and remain member names under LEX-9. `case` and `default` remain contextual, including in return values within switch arms (`grammar/statements.rs`, tested in `tests/rules.rs`).
- `expect` begins a clause only after a function's signature and its `requires` (FN-20); a function, parameter or local may be named `expect`.
- `feed`, `subscribe`, `request`, `publish`, `channel` and `adaptor` begin a declaration only where a top-level item begins (after `export` too, `adaptor` after `native` and in a test) and a name follows; `serves` only after an adaptor's head; `bind` only where an item or a test's statement begins and a name follows it or its braces; `at` only after what a `bind` names (SVC-2, SVC-11). Elsewhere each is a name.

## LEX-11

lexer: done

- Date, time and offset fields; civil and zoned forms, a zoned datetime with its offset or without one
- `lex` checks the fields itself before it returns the tokens, so each reader of a file refuses `@2026-02-30` (`lexer.rs`, tested through `hgl_parser::parse_file` in `crates/hgl_parser/tests/rules/recovery.rs`)

analyser: done

- The type goes by the parts written: a date, a time and a zone are a `zoned_datetime`, with an offset or without one (`type_facts.rs`)

## LEX-12

lexer: done

- Zone name source form. A `[` directly after a time or an offset that begins no zone is one malformed literal (LEX-18)

analyser: partial

- A folded struct constant keeps the offset requirements of evaluated fields. A skipped Boolean operand adds none (EXPR-6, `left_out_offsets`).
- No value is known of a `zoned_datetime` written without its offset, nor of a constant computed from one, by an operator, a construction or a call: it is `generic.argument_constant`, `switch.label_constant`, `list.size`, `rolling_window.size_kind`, `tuple.index` or `enum.value` where one is required, and the message says to write the offset. It is no duplicate key or member, and no `==` that reads it is folded. A side that a known left operand of `&&` or `||` skips is not read (EXPR-6), and its types are checked all the same: in a constant and in the default of a generic value parameter by the typing pass, elsewhere by this reader, which takes two types that core's operators do not only where a candidate declares exactly those, with no `requires` and no generic parameter (OPS-12). A part of a struct that holds one is read as ever. A call of an operator is followed into each candidate that its reader sees and that the types written at it admit (`constant/operator_calls.rs`), that of a block and of an `if` whose branches are of one type among them (CTRL-10); one whose types are not plain from the source is taken to admit it (`constant/left_out.rs`, tested in `tests/analyser/left_out_offsets.rs`).
- A generic argument or default can skip a Boolean call on the literal or a clock property, including a generic function or operator with one inferred type. A struct default can make that choice after substitution (EXPR-6, GEN-2d, #4715). The reader still needs a known signature and a unique implementation for these operator calls.
- The reader follows candidates admitted by the operator's labels and options (GEN-4, GEN-6a, FN-18). For a named constant inherited as an option default it compares collection elements, tuple entries and explicit struct type arguments (GEN-6f, GEN-6g, #4752). It leaves candidates possible where sizes, packs or unresolved arguments prevent that comparison. Tests in `left_out_offsets` cover both paths.
- Left: the compiler's own warning of a choice, from its own zone data (#2560).

lowering: partial

- A literal in a temporal arm is checked in wiring, whether or not the arm is selected (FN-3, #2429).
- Left: a returning argument's continuing arm that composes one is still refused (`builds_fallible_literal` in `argument_arms`, #1863).

hgraph: partial

- Emits a literal's exact zone name for provider lookup. A zoned datetime with a written
  offset checks it against the zone at that instant. Either failure is
  `date_time.zone_resolution`.
- One with no offset takes the zone's, that before the change where its local time occurs
  twice or not at all, and the process's log warns of either once for each literal
  (`date_time.offset_chosen`). An instant outside the years 1 to 9999 is
  `date_time.zone_resolution` (`hglrt::zoned_datetime_from_local`).
- The runtime has the natives for core's conversions to a `time` and in a zone, which the
  pinned core does not declare yet (hgl_core#1046). `zoned_from_local` takes the offset
  before the change, as a literal does, and warns of nothing. Tests: `temporal_tests.cpp`,
  `unlisted_natives`.
- The log states the zone data at a process's first use of the provider.
- Left: `hgl test` does not show a run's log (#2560).

## LEX-13

lexer: done

- Duration units, their order, the final fraction, whole microseconds including exact day fractions with 13 decimal places

## LEX-14

lexer: done

- `<=>` is one token

parser: done

- `<=>` continues a line as the other binary operators do

## LEX-15

lexer: done

- LF, CRLF and CR are each one line break, in the line index and in every token

## LEX-16

lexer: done

- UTF-8 check; leading U+FEFF dropped; whitespace; a character that begins no token rejected

parser: done

- Keep the prefix tree after an encoding error without reporting syntax errors on the truncated file.

## LEX-17

lexer: done

- The longest symbol is taken; `>=` is one token even after generic arguments

parser: done

- `>=` is not split to close generic arguments
- A glued `>=` that closes a type still takes the default after it, as `> =` does: on the next line, or a `{` (#1655)

## LEX-18

lexer: done

- A malformed numeric, duration or temporal run is one rejected token. A sign immediately after an offsetless date-time starts an offset if at least two digits follow it. Use whitespace before that sign to write arithmetic instead. A colon after a complete offset can separate a dictionary key from its value (EXPR-9, test `a_dictionary_separator_can_follow_a_complete_offset`).

## LEX-19

lexer: done

- Offset hours 00 to 23, minutes 00 to 59
- The UTC instant of a literal with an offset is in the years 1 to 9999

## LEX-20

lexer: done

- Float value nearest, ties to even; infinity rejected; underflow accepted

## LEX-21

lexer: done

- Block and documentation comments are tokens; `/**/` is an empty block comment

parser: done

- A comment containing a line break counts as one line break

## LEX-22

lexer: done

- One `_` between two digits

## LEX-23

lexer: done

- Hexadecimal and binary integers

## LEX-24

lexer: done

- `\u{...}` escapes

## LEX-25

lexer: done

- Text blocks

## LEX-26

lexer: done

- `\` and the line break after it are one continuation token; any other `\` is rejected

parser: done

- A continued line break is no line break

## LEX-27

parser: done

- The opening bracket of a call, parameter list, index, generic list or cardinality directly follows what it applies to
- A `<` separated from the preceding name compares in an expression, including inside a generic argument (GEN-14).

## LEX-28

lexer: done

- Tenor units, uppercase: `Y`, `M`, `W`, `D` once each in that order, or `B` alone; whole numbers; a year twelve months and a week seven days; each count in the i64 domain (`tenor.invalid`)

parser: done

- A tenor literal is a literal expression, and may begin one

## LEX-29

lexer: done

- Reads `..<` as one token and the digit run directly before it as an integer.
