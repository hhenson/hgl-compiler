## GEN-9

analyser: done

- Property domains compare converted constants by identity, distinguishing signed zeros (GEN-9a.3, GEN-13c.2). Tests: `any_and_laws`.
- A generic size or value argument makes a property domain nonconcrete. An identity may read a generic constant in scope (GEN-1, GEN-8). It cannot read an ordinary operator input. A known evaluation failure rejects, while a cold call can supply the identity even if the analyser cannot fold it (GEN-9a, ERR-9).
- Property domains are ordinary concrete value types. A generic domain rejects with `property.domain`.
- Each domain in a clause gets its laws and expects its own identity type (EXPR-5). A repeated domain in one or more clauses, or a repeated property in one clause, rejects at the later domain or property (`property.duplicate`).
- Law queries read the public operator's metadata for the concrete operand type; an ordinary or anonymous function declares no guarantee. Metadata performs no arithmetic transformation.

optimiser: planned

- A recorded law licenses no reassociation across overflow or float effects
