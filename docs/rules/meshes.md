# Meshes

`meshes.md`

The Rust engine's [hand-wired mesh](../design/hgl-rust/mesh.md) exercises
member ordering, handovers and circles (#3857). Generated meshes await #3905.

## MESH-1

parser: done

- Contextual `mesh` declarations in a module or named test.

analyser: partial

- Check the key and result types even in an unused declaration. Check generic keys again at instantiation (SVC-42).
- Export and import a mesh, attach an `impl fn`, and check asks and function arguments in composition. FN-3 allows asks within the same mesh. Both targets decline asks at the call.
- GEN-40 says which implementation a key takes.

## MESH-2

lowering: planned

- Share one member per instance and key (#3901).

hgl-rust: planned

- Build each member as a graph with its own lifecycle (#3903, #3905).

## MESH-3

lowering: planned

- Distinguish inline asks from asks outside a member, and track admission and feedback (#3901, #3902).

hgl-rust: planned

- Answer inline asks in the same cycle. An outside request reaches the mesh one cycle after it is sent, and an outside reader of a live member reads its value immediately (conditions 2–4, #3904, #3905).

## MESH-4

hgl-rust: planned

- Retain held members across reader handovers and retire members that lose their holds (#3903, #3905).

## MESH-5

lowering: planned

- Preserve member dependencies and scheduling order (#3902).

hgl-rust: planned

- Evaluate each node of a due member at most once per cycle (#3903, #3905).

## MESH-6

hgl-rust: planned

- A member's graph keeps computing on a circle. Its result publishes an `err` with code `mesh.circle` when it enters the circle and returns to what the graph holds when the circle breaks (conditions 3–4). A member read that raises the error in a `capture` can release asks and break the circle (condition 6, #3903, #3904, #3905).

## MESH-7

hgl-rust: planned

- Apply the failure and capture rules to member failures (#3904, #3905).

## MESH-8

lowering: planned

- Put joined meshes on one host and retain the order of their reads and publications (#3901, #3902).

## MESH-9

analyser: partial

- Check fixed configuration options and supply the implicit `path` on calls and function references. For a generic callback, check each option against its type after substitution. Declaring `path` rejects.
- Instance sharing and inherited paths await #3901.

hgl-rust: planned

- Keep members separate by instance (#3903, #3905).

## MESH-10

diagnostics: partial

- The catalogues list `mesh.result`, `mesh.circle` and `mesh.no_ask`. ERR-16 reserves `mesh.circle`. The analyser reports `mesh.result` at the result type. The warning and execution error await #3901 and #3905.
