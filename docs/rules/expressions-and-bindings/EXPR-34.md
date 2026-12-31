## EXPR-34

parser: done

- Parses `x is S` at comparison precedence, checked by `a_test_for_a_struct_sits_with_the_comparisons_and_takes_a_type`.
- Parses `x as S` at the same precedence, including a generic target.

analyser: partial

- Checks `x is S` of a value and `T is S` of a type, each a `bool` (`is_tests`, #2779).
- In the cast `x as S`, a value gives `S?`. A connection whose plain struct is retained gives a connection of `S?`. Other connections give `atomic<S?>` per tick. TYPE-9 can simplify this type to `S?`, as for `i64`. Each generic instance checks that the target is ordinary and uses the actual input type to decide whether a null test composes (condition 9, TIME-9a, #3868).

lowering: partial

- Distinguishes a cast of a plain connection, a lifted test or cast and a proved read. A test of a plain connection, or of a cast of one, is an entry of the value code it stands in (`Inside`), which wires what is asked (condition 8, #3967).

hgraph: partial

- Tests, casts and proved reads of a value, in a value function and a hook, a nullable and an unrelated abstract struct among them (#2779). Tests: `fixtures/struct_connections`, `examples.is_test`.
- A lifted test and cast, and a test, a cast and a proof of a plain connection as the graph is built.
- Left: a cast of a plain connection used as a connection of `S?`, returned, given on or held by a `var` (#4055).

hgl-rust: partial

- In a graph, casts and tests the struct of a plain connection, joins the tests with `!`, `&&` and `||`, and checks a cast's presence, all as the graph is built (`graphs::structs`, `hgl_engine::StructWire`).
- Left: a test or a cast of an ordinary or an `atomic` value, which nodes and value functions do not take yet (#4056).
