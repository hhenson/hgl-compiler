# Single-member updates (#3580)

Run `cargo bench -p hgl_engine --bench table` for times and add
`--features table-reads` for counters. The first table includes a delta
read. The older update/churn table below it times writes alone.

One tick drains the previous change, writes one existing i64 key and reads
the changed key and value. The plain HashMap stores a stamp and value per
key, lists the changed keys once and looks up each listed value. Slot order
is insertion order. Random uses the same seeded permutation for all three
paths. Bind the EntryIds before timing. Each sample visits every member,
repeating whole passes to reach at least 100,000 ticks.

Median ns/tick of three samples. Each pair is before → after. The baseline
is #3574 with the same benchmark, including the bound-write path added for
measurement. Times vary with load, including the unchanged plain map.

| Keys | Order | Dict by key | Dict by EntryId | Stamped HashMap |
| ---: | --- | ---: | ---: | ---: |
| 1,000 | random | 39.4 → 30.1 | 24.2 → 17.6 | 9.6 → 9.3 |
| 1,000 | slot | 36.9 → 30.1 | 24.8 → 17.8 | 9.5 → 9.2 |
| 100,000 | random | 89.2 → 34.9 | 30.1 → 16.7 | 16.5 → 11.0 |
| 100,000 | slot | 50.7 → 31.6 | 23.2 → 18.0 | 16.4 → 11.1 |
| 1,000,000 | random | 219.0 → 81.9 | 67.8 → 38.6 | 49.3 → 29.9 |
| 1,000,000 | slot | 116.1 → 43.9 | 24.2 → 18.0 | 41.9 → 36.0 |

## Logical reads per tick

Count accesses to the named fields, including repeated reads, and distinct
64-byte regions containing their starting addresses. A bucket or chain link
is one index access. These software counters exclude stores, table headers,
block directories and the input trace. They do not measure hardware misses.

| Keys | Path | Word | Key | Entry | Stamp | Index | Touched | Regions random | Regions slot |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | key | 8.52 → 6.14 | 2 | 1 | 1 | 1.52 → 1.13 | 3 | 7.28 → 4.75 | 6.42 → 4.00 |
| 100,000 | key | 8.57 → 6.12 | 2 | 1 | 1 | 1.57 → 1.11 | 3 | 7.38 → 4.73 | 6.50 → 3.98 |
| 1,000,000 | key | 8.52 → 6.09 | 2 | 1 | 1 | 1.52 → 1.07 | 3 | 7.30 → 4.66 | 6.42 → 3.91 |
| 1,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.24 → 3.50 | 4.38 → 2.75 |
| 100,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.25 → 3.50 | 4.38 → 2.75 |
| 1,000,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.25 → 3.50 | 4.38 → 2.75 |

At a million random keys, the keyed path still takes 2.74× the map.
Reading the index bucket determines which slot to fetch next. Tags reject
most collisions there, at a cost of 12 index bytes per slot instead of 8
before spare capacity. The slot itself still costs 40 bytes for i64 keys and
values. Packing its fields alone reduced regions to 5.55 but took 277.7 ns.

Skipping lookup brings the same update to 1.29×. This requires the caller
to bind and retain a 16-byte EntryId per member, checked for table identity,
membership and generation. Moving the entries into hash buckets to remove
the dependent read would move them at splits and require another way to
preserve stable slot identities (END-10). The three touched-list reads
are drain, finish and delivery, all on a single element in this workload.
