## ERR-4

analyser: done

- `error(message: text, code: optional_code)`: each by its name, `message` a `str` and required, `code` a `str?`; `.message` is a `str` and `.code` a `str?`
- A graph instance refits newly known `message` and `code` values, including any required read of the message (GEN-7, ERR-12).
- `.context` is an `error context?`, a type of this compiler's, whose `.node` and `.phase` are a `str` and `.evaluation_time` a `datetime`, read under ERR-12 and never assigned (`binding.immutable`)
- An assignment to `.message`, `.code` or `.context`, wherever the error is reached from, and the same place given to a `var` parameter, rejects with `binding.immutable` and not `argument.place`; a call's own `.message` stays `argument.place` (FN-15). Tested in `errors.rs` (#1282).

lowering: done

- A member read of an error or a context is a read step of its own (`hgl_lower::wire::reads`).

hgraph: done

- Emits error construction, message and code reads, equality and nullable provenance,
  and a direct property read of an error connection: a node of its own, the value
  read lifted over the connection, which fails on a read of a null context (FN-6,
  ERR-12). The runtime retains the first failure location on propagation and
  gives graph wiring failures construction provenance.

hgl-rust: partial

- An `error` with its message, code and context, made by the program or caught by a
  `capture` (`hgl_engine::CapturedError`, #5191).
- The message of a failed operation is hgraph's for a division by zero, a null read and a
  missing key, and elsewhere the code.
- Left: the equality of two errors, and the record of an `error` that an `eval` gives.
