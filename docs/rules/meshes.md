# Meshes

`meshes.md`

The Rust engine's [hand-wired mesh](../design/hgl-rust/mesh.md) exercises
member ordering, handovers and circles (#3857). Generated meshes await #3905.

## MESH-1

parser: planned

- Contextual `mesh` declarations in a module or named test (#3899).

analyser: planned

- Check the key and result types, export and import the declaration, and read asks in composition (#3899).

## MESH-2

lowering: planned

- Share one member per instance and key (#3901).

hgl-rust: planned

- Build each member as a graph with its own lifecycle (#3903, #3905).

## MESH-3

lowering: planned

- Distinguish inline asks from asks outside a member, and track admission and feedback (#3901, #3902).

hgl-rust: planned

- Deliver inline asks in the same cycle and outside asks in a later cycle (#3904, #3905).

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

- Publish `mesh.circle` for each member on a circle, resume computation when it breaks, and support capture of a member read (#3903, #3904, #3905).

## MESH-7

hgl-rust: planned

- Apply the failure and capture rules to member failures (#3904, #3905).

## MESH-8

lowering: planned

- Put joined meshes on one host and retain the order of their reads and publications (#3901, #3902).

## MESH-9

analyser: planned

- Resolve and share instances by generic arguments, options and path (#3899, #3901).

hgl-rust: planned

- Keep members separate by instance (#3903, #3905).

## MESH-10

diagnostics: partial

- The catalogues list `mesh.result`, `mesh.circle` and `mesh.no_ask`. ERR-16 reserves `mesh.circle`. Reporting awaits #3899, #3901 and #3905.
