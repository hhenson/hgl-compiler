# Single-member updates (#3580)

Run `cargo bench -p hgl_engine --bench table` for times and add
`--features table-reads` for counters. The first table includes a delta
read. The older update/churn table below it times writes alone.
Add `-- --large` in either mode to check slot reuse beyond 24 bits.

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
| 1,000 | random | 51.3 → 47.8 | 33.0 → 29.2 | 15.7 → 17.4 |
| 1,000 | slot | 50.9 → 39.3 | 30.5 → 27.5 | 15.0 → 17.5 |
| 100,000 | random | 133.4 → 105.0 | 82.2 → 32.9 | 36.7 → 43.2 |
| 100,000 | slot | 132.2 → 69.3 | 30.8 → 20.8 | 28.7 → 36.2 |
| 1,000,000 | random | 398.6 → 231.9 | 144.8 → 104.4 | 99.7 → 88.6 |
| 1,000,000 | slot | 234.6 → 124.5 | 32.3 → 28.3 | 93.1 → 85.3 |

## Logical reads per tick

Count accesses to the named fields, including repeated reads, and distinct
64-byte regions containing their starting addresses. A bucket or chain link
is one index access. Even a bound write can advance a split. Count its
source, pending and destination buckets, overflow links and slot words.
The zero index reads below apply to bound updates after splits settle.
The counters exclude stores, other header fields, block directories and
the input trace. They do not measure hardware misses.

| Keys | Path | Word | Key | Entry | Stamp | Index | Touched | Regions random | Regions slot |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | key | 8.52 → 6.14 | 2 | 1 | 1 | 1.52 → 1.13 | 3 | 7.28 → 4.75 | 6.42 → 4.00 |
| 100,000 | key | 8.57 → 6.12 | 2 | 1 | 1 | 1.57 → 1.11 | 3 | 7.38 → 4.73 | 6.50 → 3.98 |
| 1,000,000 | key | 8.52 → 6.09 | 2 | 1 | 1 | 1.52 → 1.07 | 3 | 7.30 → 4.66 | 6.42 → 3.91 |
| 1,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.24 → 3.50 | 4.38 → 2.75 |
| 100,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.25 → 3.50 | 4.38 → 2.75 |
| 1,000,000 | EntryId | 7 → 5 | 1 | 1 | 1 | 0 | 3 | 5.25 → 3.50 | 4.38 → 2.75 |

At a million random keys, the keyed path fell from 4.00× to 2.62× the map.
Reading the index bucket determines which slot to fetch next. Tags reject
most collisions there, at a cost of 12 index bytes per slot instead of 8
before spare capacity. The slot itself still costs 40 bytes for i64 keys and
values. In the initial investigation, packing alone cut regions to 5.55
but raised time from 219.0 to 277.7 ns.

Skipping lookup brings the same update to 1.18×. This requires the caller
to bind and retain a 16-byte EntryId per member, checked for table identity,
membership and generation. Moving the entries into hash buckets to remove
the dependent read would move them at splits and require another way to
preserve stable slot identities (END-10). The three touched-list reads
are drain, finish and delivery, all on a single element in this workload.
