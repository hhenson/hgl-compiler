## FN-6

analyser: partial

- In a graph a value function or a value candidate called with a connection among its arguments gives a connection, and one called with ordinary values alone an ordinary value
- Each call records whether it is lifted: in a graph's body, of a value function or a value candidate that marks no parameter `var` (FN-15), given a connection; its arguments that are connections are the node's inputs, and the rest its configuration
- An outputless value helper used in composition with a connection is a sink.

lowering: partial

- Turns a value helper over connections into a lifted step: its connections are the node's inputs and the rest its configuration (`hgl_lower::wire::lifting`).
- Omitted configuration uses the selected parameter type, including for an empty list inherited from an operator and a tuple whose entries come from a bound type pack (GEN-6g, GEN-10d, UNIT-8, #3175).
- Left: a lifted call of a native that takes a function is reported (`LIFT_INSTANCE`).

hgraph: partial

- Wires a helper's temporal inputs and binds ordinary arguments and omitted defaults as
  configuration. Includes the value-function eval path.
- Ordinary positional packs, statement defaults and constant set or dictionary inputs work on supported schemas.
- An omitted `T?` whose default may fail, a result read as its `T?` or an ordinary
  nullable-returning value function, is evaluated where the graph is built and held as the
  `std::optional` it gives (EXPR-14, ERR-6).
- The node calls the instance that the call's own arguments select, also where a constant of the graph decides it, as the pattern of a `format` does (GEN-2, FMT-3, #745).
- So does a helper with no result, as a `debug_print` of connections that no graph candidate takes (DBG-1, #1570).
- Left: the forms the `lowering` entry reports.

hgl-rust: partial

- Scalar natives and concrete HGL functions lift over active inputs. Boolean
  packs admit each connected operand. Equal calls share the first site (FN-3).
- Omitted scalar defaults of lifted value functions run in their declaration
  scope during composition. A fault stops composition through nested calls.
  Omitted non-const temporal inputs still require a supported literal or a
  silent connection.
- After all required inputs are valid, missing connected inputs take their
  defaults in written argument order (EXPR-2, FN-11). A set or a dictionary is given as a
  list of its own, once each entry is whole, and a result of either is published whole
  (#5199). Other delayed admission remains unsupported.
