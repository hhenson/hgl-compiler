## GEN-11

analyser: partial

- In a graph, a connection given to a function's parameter binds its generic parameters from the connection's type, at a `ref` parameter as at any other, and a `ref` result is a connection of its type (FN-16): no type holds a reference, and inference removes none
- A window given to a value function's parameter binds as the `list<V>` it holds (TYPE-11, FN-1)
- The place of a lifted value function's argument binds nothing of a call's result where a `requires` lists what the result can be, the place's type is not listed, and the call writes a listed type that lifting passes as another (GEN-11a condition 2, #4071). A listed place still binds. Where the list names a type that only an argument says, that argument is read first. Tests: `lifted_outputs`
- Left: an operator's call; a requested output's nested variables
