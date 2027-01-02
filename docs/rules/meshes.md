# Meshes

`meshes.md`

The Rust engine's [hand-wired mesh](../design/hgl-rust/mesh.md) exercises
member ordering, handovers and circles (#3857), asks from outside, members as
clients of services, and `capture` (#3904). Generated meshes await #3905.

## MESH-1

parser: done

- Contextual `mesh` declarations in a module or named test.

analyser: partial

- Check the key and result types even in an unused declaration. Check generic keys again at instantiation (SVC-42).
- Export and import a mesh, attach an `impl fn`, and check asks and function arguments in composition. FN-3 allows asks within the same mesh. Both targets decline asks at the call.
- GEN-40 says which implementation a key takes.

## MESH-2

lowering: partial

- `hgl_lower::meshes` has each implementation that a key can take as one graph, with the parameter that is the key, for each set of generic arguments in use in an application or a test (conditions 2 and 4). A block and a candidate with generic parameters are made for the arguments that take them.
- Left: one member per instance and key, which the host makes (#3903, #3905).

hgl-rust: partial

- A hand-wired member keeps its initial payload when a later reader supplies the same key with different non-key fields (condition 2, TYPE-25.4).
- Left: generate member graphs from HGL (#3905).

## MESH-3

lowering: done

- An ask is a step of its own (`Wired::Ask`) with the mesh, the key, the options and the path it writes. That of a mesh given to a `map` or a `capture` is in the child. A graph that a member and an entry call is written once, and `Stands` says where it is composed, so whether the ask is in line (condition 1).
- An ask is a sink (`Graph::holds_sink`), so one whose result nobody reads stays and has no `statement.no_effect` (condition 5). Two equal asks stay two (FN-3).
- `Stands::key_delivery` puts each outside key change, including release, through feedback. Service timing reads the live result directly from the host (conditions 3 and 4).

hgl-rust: planned

- Answer inline asks in the same cycle. An outside request reaches the mesh one cycle after it is sent, and an outside reader of a live member reads its value immediately (conditions 2–4, #3904, #3905).

## MESH-4

hgl-rust: planned

- Retain held members across reader handovers and retire members that lose their holds (#3903, #3905).

## MESH-5

lowering: done

- Condition 5: the run ranks the host as one node between the services its members read and the consumers of their sends, publications and results.

hgl-rust: planned

- Evaluate each node of a due member at most once per cycle (#3903, #3905).

## MESH-6

hgl-rust: planned

- A member's graph keeps computing on a circle. Its result publishes an `err` with code `mesh.circle` when it enters the circle and returns to what the graph holds when the circle breaks (conditions 3–4). A member read that raises the error in a `capture` can release asks and break the circle (condition 6, #3903, #3904, #3905).

## MESH-7

hgl-rust: planned

- Apply the failure and capture rules to member failures (#3904, #3905).

## MESH-8

lowering: done

- Condition 1: `MeshRun::groups` has the joined meshes of each run, over the implementations that it lays out, the graphs that they call and the functions that they give. A group is one host.
- Condition 2: `ServicePlan::composition` includes hosts. Direct service reads lead to the host and its sends and publications lead to their readers. Feedback breaks these dependencies.
- Conditions 3 and 4: every implementation laid out must have its services bound. The group calls them as one adaptor. An outside ask counts as a call of a subscribe for cycle detection. Tests in `meshes`, `flow` and `service_timing`.
- Condition 3: admission checks a selected implementation even when it has no instance. A default block that the choice replaced contributes no calls (GEN-40, SVC-11).
- Service timing and cycle checks follow each program's dispatch choices. An abstract selector or a call on a round gates the reachable bodies as a temporal switch. A concrete call entering a round stays plain. References to a layout preserve its asks and sends (GEN-39e, GEN-39g.4, GEN-39g.6, SVC-23, SVC-39). The run still checks every implementation laid out for a mesh. Tests in `meshes` and `service_timing`.

## MESH-9

analyser: partial

- Check fixed configuration options and supply the implicit `path` on calls and function references. For a generic callback, check each option against its type after substitution. Declaring `path` rejects.
- GEN-7 checks a configured callback again when an instance selects an implementation. A connection used as a mesh option gives `connection.as_constant` (#4264).
- A configured mesh passed through a function parameter supplies its written option values as hidden arguments in source order (FN-17, FN-18, #4205). The specialization key records the ordered option names, and the lowered ask takes defaults for omitted options.

lowering: partial

- Condition 3: `Stands::path` gives the path of the instance that an ask is for. One of the member's own mesh with no path is for the member's, and any other for the instance at none. An option left out has its default in each ask.
- Condition 5: generic arguments that change without end are `generic.instance_limit`.
- A `path` from a constant that the compiler does not work out is refused in a run that reaches it, as that of a service is (local `admission.path_unread`). This includes paths in candidates of a called mesh.
- Left: the values of options, and `graph.instance_limit` (#3905).

hgl-rust: planned

- Keep members separate by instance (#3903, #3905).

## MESH-10

diagnostics: partial

- The catalogues list `mesh.result`, `mesh.circle` and `mesh.no_ask`. ERR-16 reserves `mesh.circle`. The analyser reports `mesh.result` at the result type. The execution error awaits #3905.

lowering: done

- `mesh.no_ask` is told at the function that a run statement takes, by `hgl check`, `emit`, `build`, `run` and `test`, for each mesh that it calls through the graphs below it. None is told where the run may ask more than is known: below a graph or an adaptor with no instance, or where the run fails admission. `@suppress_warning` before that function acknowledges it (ERR-10).
- An admitted run keeps this warning when a target cannot write the graph, for example when a cycle appears only with a temporal child treated as one node.
