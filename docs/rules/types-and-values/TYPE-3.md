## TYPE-3

analyser: partial

- Nominal identity by declaration and complete generic arguments, a value argument by its value (UNIT-13): `Scaled<1>` is `Scaled<1.00>`, and `Scaled<-0.0>` is not `Scaled<0.0>`; a parent is an abstract struct, listed once
- Abstract constructors reject in value functions, graph composition and node hooks.
- An `atomic<...>` of a struct is taken where an `atomic<...>` of an abstract struct it inherits from is expected; a candidate for the exact atomic, or a lifted one for the struct itself, outranks one for its parent, and nothing else inside a payload widens (GEN-5, #2375). A `?` that marks omission, on the argument or a parameter, is no part of that comparison (TYPE-14, #2532).

lowering: partial

- Says whether another struct inherits from a struct, and gives a struct's field by member for a value of its type (`hgl_lower::types::inherited`, `field_of`).
- Lowers a connection of `atomic<Child>` given where `atomic<Parent>` is expected as a `Wired::View` converting each whole publication (#2778).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Uses nominal C++ struct types and abstract bases, generating a template for supported
  generic arguments, a type pack among them, written last (`template <class... Ts_>`, #1689).
  A struct with a pack is a parent and has parents, and passes its pack on inside a
  parent's own pack (GEN-10).
- An abstract field whose name matches its type can be constructed and read through
  a concrete subtype.
- Writes `atomic<Shape>` (alone, as `atomic<Shape?>`, in a dictionary or list, and as
  a field of an atomic struct `atomic<Box>`). HGraph's nominal bundles record
  the nearest parents with schemas. A whole value retains its concrete type and fields
  through an upcast, even when the concrete type changes on the next tick (#3854).
  A null field can require a generic leaf before any constructor runs.
  Registration follows substituted fields. The analyser infers leaf arguments
  from the parent and checks pack bounds, repeated captures, sizes and requirements.
- Left: Reports self-containing structs (TYPE-6), plain (non-atomic) abstract temporal
  structs (#2778 part 2), unsupported fields or bases, and
  template applications that lose window identity or would duplicate nullability.
  An argument that holds an atomic is declined where the struct has the parameter
  in a `delta<T>` field, or a list or a dictionary of a struct of it that holds
  itself (TYPE-6), and an atomic argument where it has a field of `T?` (#2593).
  Value parameters outside the supported constant kinds are not emitted, nor is a
  second pack of a struct, or one that fields name other than as a tuple's position (GEN-10).

hgl-rust: partial

- The Rust engine identifies concrete struct layouts by qualified declaration, version and ordered fields. Emission of generic instances and inheritance remain open.
