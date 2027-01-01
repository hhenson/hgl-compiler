## ERR-16

parser: done

- `errors { ... }` is a declaration of a file, at any place among its declarations: one or more string literals, a comma after the last allowed. `errors` begins it only where an item begins and `{` follows; an empty block is `syntax.expected_token`. A documentation comment documents the code it precedes (SDOC-1). A test context holds none (TST-1).

analyser: done

- A warning code such as `node.no_activation` can be declared and matched by `assert raises` on a user error. The warning itself never satisfies the assertion (TST-10).
- A module's first block is its registry; its accepted codes are the catalogue's execution codes, its registry and the registries of the modules it imports, directly or through their imports.
- GEN-42 adds `impl.unmatched` and `graph.instance_limit` to the execution catalogue. Both are accepted in `error(...)` without a declaration and rejected in `errors { ... }` (`name/error_code.duplicate`).
- `struct.unknown` is reserved the same way. Lowering identifies the TIME-9a failure. Both targets fail with it as the graph is built (#3967, #3968).
- `mesh.circle` is reserved the same way. Its member error is pending (MESH-6, #3903, #3905).
- `error_code.duplicate`: a second block (the later one, whose codes the module does not take), a code written twice, an execution code of the catalogue, and a code a module it imports declares.
- `error_code.unknown`: a `code` of `error(...)` written as a string literal that the module does not accept; one given any other way is not checked. `assert raises` takes an accepted code (TST-10), and so does an `expect` line (FN-20).

hgraph: done

- Guards and `assert raises` keep every byte of the decoded code, including U+0000 (FN-20, TST-10). A computed code reaches `capture` even when no module declares it (`hgl_cli`'s `expect_guards`, #4866).
