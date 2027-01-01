## GEN-2

parser: done

analyser: partial

- A default can index a list with arithmetic on another generic parameter. An out-of-range read rejects the call taking that default (GEN-2d, ERR-9).
- A generic function rejects a `T?` connection at a parameter `T` or `atomic<T>` whose T is settled and not nullable (FN-11, ERR-15). Left: other parameters and operator candidates still read it when it runs (#2157).
- A positive `any T in field_types(Row) { T == list<i64, N> }` binds a list size in a bare struct application, before the defaults: the first field that fits where the `any` is the whole `requires`, and otherwise the one size that every fitting field gives. Left: fields that give different sizes beside another conjunct, a `Row` with parents or parameters, a binding of anything but a list size, and a view of a parameter.
- A later argument widens a parameter to an abstract struct the type decided inherits from. A `list<T>`, a set or a dictionary of it is not widened (TYPE-3, #2375).
- A struct's default that compares two struct constants, `const b: bool = (A == B)`, has the value that the candidates its declaration sees give it, also where a test declares a `compare_` of its own (GEN-2d, TST-1, #5543, `generic_defaults`). Left: one declared beside a default that names a later parameter.
- Left: a struct's default that gives another generic parameter to a value function, `const m: i64 = twice(n)`, has no value where the struct is named bare.
- Left: packs; temporal bodies

lowering: partial

- Left: a call, or a lifted call, of an instance that is not written is reported (`WIRE_INSTANCE`, `LIFT_INSTANCE`).

hgraph: partial

- An instance's constant declared `T` and given to a `T?` parameter is
  reported (TYPE-14).
- Left: An unresolved or unavailable instance is reported. Generic struct template and
  argument limits are under TYPE-3. A native argument outside the supported type and
  constant representations is reported.

hgl-rust: partial

- Left: callable specialization and lifted user value functions.
