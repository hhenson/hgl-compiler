## EXPR-16

parser: done

- Reads `..<` only in a loop's iterable, with additive expressions as bounds. In a value position the parser reports the illegal range as one expression.

analyser: done

- A range binds one `i64` in each pass. In composition a bound is any ordinary value fixed when the graph is built, a local or a `const` parameter among them, in a statement and in a loop form (#2605). A live connection cannot supply a bound (`connection.as_constant`).
- In composition, where both bounds are compile-time constants, the name is a constant in each pass (CTRL-16, #1277).

lowering: done

- A composition loop's passes over an ordinary half-open range (`hgl_lower::each`).

hgraph: done

- Evaluates both bounds once in order and visits the increasing values before the exclusive end. A graph composes its passes while it is built.
