## TYPE-15

parser: done

- The suffix covers the whole preceding type.

analyser: partial

- `list<f64?>` and `list<f64>?` are two types
- A published scalar null takes the null branch. Invalidation, which reads
  as null (FN-11), and silence in `demo.nullable_branches` exercise separate
  observations (TIME-1, ERR-12).

lowering: partial

- A graph's `==` or `!=` of a nullable scalar or tuple connection with null, or with a second connection of its type, is a read step of its own: the two are compared whole (`hgl_lower::wire::reads`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Keeps null distinct from invalidity and silence in nullable scalar and enum
  connections. A supported bundle's absent optional field reads as null.
- A graph's comparison of a nullable scalar or tuple connection with null
  publishes a Boolean on each input publication, including a published null
  (#1777), and reads one that loses its value as null (FN-11, #2584).
- A graph's comparison of two connections of one nullable type publishes a
  Boolean on each publication of either, two nullables compared whole, as a
  lifted `eq_<T>` does.
- Keeps a published null of a nullable struct, `Quote?`, or of a nullable
  tuple apart from silence: it replays and records a present value, a null,
  and a present value again (#1777).
- An invalid or null nullable struct needs a complete delta to publish a
  present value. A partial delta that sets a field fails, and a delta that
  sets no field leaves the endpoint unchanged (TYPE-16, TIME-7, #3227).
- The runtime reads a keyed nullable struct or tuple whole and packs its
  payload through hgraph's value adapter. A partial struct delta uses the
  entry's held fields, including those written earlier in the same evaluation
  (TYPE-14, TYPE-16, TIME-7, #3229). The emitter still declines these
  dictionary entries.
- Left: a nullable of a struct with an optional struct field or a list field
  (at any depth, including behind an atomic field), a graph's null test of a
  `Quote?` connection and its comparison of two are declined (#965, #1234).
  Unsupported optional field forms follow TYPE-9.
