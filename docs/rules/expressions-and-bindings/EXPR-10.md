## EXPR-10

parser: done

- A named-entry brace directly after a symbolic operator holds its configuration. The brace needs at least one entry.
- Reads the same configuration before a call's parentheses. In a control header a configured call must be parenthesized.

analyser: partial

- A brace entry names a configuration parameter first, then a generic value parameter, then an ordinary parameter. Functions, named operators and symbol operators use this order. Rejects repeated and unknown entries and entries no candidate for the operands declares.
- The configuration of `&&`, `||` and `!` is read as the named call's, in value code and a graph (#1280). The left operand of a link narrows no read in the right one (EXPR-20, ERR-12). Tests: `operator_symbols`, `selections`, emit `checked_calls`. Configuration after a callable name awaits #363.
