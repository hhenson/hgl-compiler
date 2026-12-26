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
is #3574 at `bc99fed7` with the same benchmark, counters and bound-write
path added for measurement. Times vary with load, including the unchanged plain map.

| Keys | Order | Dict by key | Dict by EntryId | Stamped HashMap |
| ---: | --- | ---: | ---: | ---: |
| 1,000 | random | 51.3 → 41.9 | 33.0 → 21.8 | 15.7 → 11.0 |
| 1,000 | slot | 50.9 → 37.4 | 30.5 → 20.9 | 15.0 → 11.8 |
| 100,000 | random | 133.4 → 80.4 | 82.2 → 31.0 | 36.7 → 30.6 |
| 100,000 | slot | 132.2 → 48.5 | 30.8 → 23.6 | 28.7 → 24.2 |
| 1,000,000 | random | 398.6 → 197.7 | 144.8 → 90.7 | 99.7 → 74.2 |
| 1,000,000 | slot | 234.6 → 105.6 | 32.3 → 20.2 | 93.1 → 64.7 |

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

At a million random keys, the keyed path fell from 4.00× to 2.66× the map.
Reading the index bucket determines which slot to fetch next. Tags reject
most collisions there, at a cost of 12 index bytes per slot instead of 8
before spare capacity. The slot itself still costs 40 bytes for i64 keys and
values. In the initial investigation, packing alone cut regions to 5.55
but raised time from 219.0 to 277.7 ns.

Skipping lookup brings the same update to 1.22×. This requires the caller
to bind and retain a 16-byte EntryId per member, checked for table identity,
membership and generation. Moving the entries into hash buckets to remove
the dependent read would move them at splits and require another way to
preserve stable slot identities (END-10). The three touched-list reads
are drain, finish and delivery, all on a single element in this workload.
