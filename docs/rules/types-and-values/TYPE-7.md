## TYPE-7

parser: done

- `.member` read as an expression where an operand is due

analyser: done

- Numbering starts at zero or the written number. No two members share a number. A non-integer, including `null`, a bare member or an ill-typed operation, gets `enum.value`. A failed evaluation gets `constant.failure` (ERR-9). An unnumbered member after the largest `i64` gets `enum.overflow`.
- The constant reader checks the operand of `!` (EXPR-6). Integer `//` and `%` fold with `.fail` or `ZeroPolicy.fail` as with the default policy. A floating-only policy gives `operator.no_candidate` at the symbol (NUM-12). Only an operator can await operator selection. A set literal gets `enum.value`.
- A member is of its enum, and `.member` is given its enum by the type its place expects
- A call of the enum's name constructs a member from an `i64` or a `str`, one argument by position; a constant that is no member's number or name is `member.unknown`
- An ordinary nullable or result argument reads its payload (ERR-12, ERR-15). Wrapped connections require an adaptor.
- A construction from a constant that names a member, including a present nullable number or name, is read as that member: a `switch` label, a `const` argument and a generic value argument take it as they take `Side.buy`
- Core's `convert` candidates select explicit conversions to a member's name or number and from its number (OPS-4, OPS-7).

lowering: done

- In a graph a constructor given a connection is a lifted value function of the number or the name (`wire::written`, FN-6) (#1584).

hgraph: done

- Emits enum members and constructs members from names or numbers. Supplies enum
  payload, constant and trace forms.
- Supplies the enum's source names and numbers to Core's conversion natives.
- Writes scalar and nullable ports for empty enums. In a lifted conversion
  a number gives an Err in a checked result, raises `convert.invalid` with
  `invalid: .fail`, or gives null in a nullable result (OPS-7, proposed).
- A dynamic constructor whose number or name is no member's fails with
  `enum.no_member`.
