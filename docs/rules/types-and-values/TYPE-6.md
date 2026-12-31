## TYPE-6

analyser: done

- No struct inherits from itself; a struct holds itself only through a field that is optional, `Node?`, `atomic<Node?>` or `atomic<Node>?`, or that holds it only as elements of a collection that may be empty; the field's default is `null` or `[]`, and the structs below keep a null one; the field passes each generic parameter on whole, type and constant arguments alike (`Link<N>`, not `Link<N + 1>`); an abstract-typed field holds each descendant
- A collection on the path is inside an `atomic<...>`, or is an unsized list or a dictionary whose elements are each an `atomic<...>`: `dict<str, atomic<Folder>>`.
- A recursive field names a struct of another module, by which it holds its own, inside an `atomic<...>` at every place. Such a field makes no field of another module recursive: each module's fields are judged without those of the others.

lowering: partial

- Follows the struct declarations named by field types, including generic
  arguments, to detect a path back to the starting declaration
  (`hgl_lower::types::holds_itself`).
- The walk stops at windows and omits descendants of abstract field types.
  The analyser checks those descendants. See hgraph below for layout limits.

hgraph: partial

- Emits abstract parent values and accesses inherited fields through the concrete
  struct's generated implementation.
- Writes a nullable recursive field that terminates in a null default: the
  payload is `hglrt::recursive<T>`, an indirect value that names the struct
  without needing it complete and copies, compares, hashes and writes as the
  optional it stands for. Its name in a generic application is `T?`.
  The library still names the struct (`hglrt::type_named`) and its
  nullable form (`hglrt::nullable_of`, used by result reads under ERR-15).
- Writes ordinary values even when a cycle prevents writing a delta
  (TYPE-16). For example, `struct Link { tail: Link? = null }` would need
  its own delta as a property. Neither `Link` nor a struct that requires
  its delta, such as `struct Holder { link: Link }`, gets a delta or
  temporal bundle. This also applies through a generic field such as
  `Box<Link>` when `Box<T>` stores a `T`. An ordinary field declared
  as `delta<Link>?` itself requires the missing delta and is reported.
  A result publishes whole, and set elements and dictionary keys need
  only values, so these uses of `Link` preserve the holder's delta.
- Holds a dictionary or a list that leads back to its own struct, such as
  `parts` of `struct Group: Shape { parts: dict<str, atomic<Shape>> = {:} }`, as
  one opaque value in the struct's nominal bundle. hgraph 0.9.41 cannot realize
  such a map, and then builds no graph that holds a `Shape`, nor read the
  elements of such a list (#4561). `atomic<Group>` and
  `atomic<Shape>` carry the struct whole. A plain `Group` connection is
  reported. Fixture `given.own_kind`.
- Left: Reports uses of the missing delta or bundle and unsupported
  recursive layouts such as `atomic<Node?>`, `atomic<Node>?` and
  `atomic<list<Node>>` fields of `Node`. A generic struct whose field is
  written `T?`, applied to a recursive struct, is reported as that
  application: its template writes the field as an optional of it, where
  the application's is the indirect value.
