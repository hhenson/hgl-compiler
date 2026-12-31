## TYPE-4

analyser: partial

- A field's type, and so its optionality, agrees between a struct and its parents, and between parents; `name = value` overrides a parent's field; one member to a name; a default of null only on an optional field
- A default is read as a value of what its field's type publishes: the field's type, an `atomic<...>` of a composite's whole payload (TYPE-9) or a window's arrival, or the delta of one for a window of nullable values (TYPE-11, TIME-7); `name = value` as one of the parent's field (`type.mismatch`). It is kept for the stages after, `Module::defaults`; each field a struct has says which default a construction takes
- Reading a composite `atomic<V>` or `atomic<V>?` field of an ordinary struct value yields its payload (`V` or `V?`), while a temporal connection and hook endpoint operations keep the field's `atomic<...>` boundary (TYPE-9, TIME-9).
- A generic struct's default that a construction leaves to stand is checked as its field's type in that application, and one that does not fit rejects at the construction (GEN-13).
