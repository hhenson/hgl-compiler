## GEN-14

parser: done

- `<` after a name read as generic arguments or comparison. When both parse, retain both subtrees through the enclosing operators and comma list (EXPR-1, EXPR-2). A nested comma can end an arrow (FN-10) or distinguish a set from a block (EXPR-9, CTRL-10). Delta labels and additive-only operands constrain the trial (TYPE-16, EXPR-16, GEN-3).
- A spaced `<` after a name can compare inside a generic argument (LEX-27). A bare `>` closes the current list, and parentheses admit a greater-than comparison (GEN-14c). Each angle list isolates its runs from restrictions outside the list. Comparison trials distinguish a comma list from a single expression at the same source range.

analyser: partial

- Independent runs in a comma list cost the sum of their alternatives. A list of 200 calls such as `make<Key, Val>(0)` checks under one allowance (#2198). Runs that can change the same entry, as in `[a<b, c>(d) + e<f, g>(h)]`, overlap. Exceeding the allowance reports local `generic.choice_limit` at the enclosing expression.
- In a struct's application the parameters after the type pack take the last arguments, and the pack what is left (GEN-10c, condition 4). A call's list still gives a pack every argument from its place on. A type parameter before an expansion of a ranged length is a type there: `Tagged<T, ...Us>` with nothing for `const n` is `generic.argument_kind`, judged once the signature has said what `T` is (GEN-13, GEN-14a, #2478).
- A generic call directly inside a chosen comparison is checked as an ordinary call.
- The original name decides which subtree to check. Comparisons use ordinary operator typing, including when a comma supplies another argument to the enclosing call. A generic binding checks each argument against its parameter’s kind without fallback. Rejects an invalid application when `<` touches a generic function or operator name. A generic type name used in a comparison also rejects. A deferred unqualified operator call replays through its constructor arm in an undecided run; a run with no constructor arm has no unqualified name to replay and stays deferred (partial, GEN-7).
- A contextual `Type` argument supplies the descriptor in a known type slot and uses ordinary value lookup in a value slot. Callable signatures and constraints settle their declared slots before call arguments are read, including operator and pack slots. Where the call supplies the kind, module/imported constants and local value bindings take precedence over the descriptor fallback. Value-only lookup diagnostics are retained only on the value path; GEN-8 still requires a constant.
- With no value named `Type`, a known value slot rejects the descriptor as the wrong argument kind, including struct annotations and constructors.
- Function pairs defer the contextual spelling until the existing FN-4/6 role selection supplies the receiving signature. Declaration order cannot choose a type or value interpretation.
- A named constant or generic value parameter supplied to a type slot reports `generic.argument_kind` in a written named type, constructor, call or `instantiate` request (#1393). The first operand of built-in `list` is a written type and keeps the UNIT-10 name check.
- After a pack argument whose length is a range, the next argument reports `generic.argument_kind` if every permitted length puts it in a slot of the other kind. If some length fits, the application is left for the pass that resolves the pack (GEN-10).
- Checks the generic arguments of an `instantiate` request against the target callable (or pair) parameter kinds, arity, pack bounds, and dependent value-parameter types (#1018).
- The name of a parameter or a local where every place is a type's is `generic.argument_kind` alone, in a call and a constructor (GEN-14a, #1622). Tests: `operator_symbols`.
