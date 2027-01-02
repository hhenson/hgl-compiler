# Services

The [cheat sheet](../cheat-sheet.md) says what **not yet** and **In hgraph** mean.

An interface input ends with its type followed by `)`. A trailing comma here is a syntax error ([SVC-2][svc]).

| Declare | Call | Adaptor reads; assigns | Rule |
| --- | --- | --- | --- |
| `export feed`<br>`fee() -> i64` | `fee()` (a file-level declaration can continue across one line break after `feed`) | nothing; `fee = 5` | [SVC-4][svc] |
| `export subscribe price(symbol: str) -> i64` | `price(symbol)` | `price.keys` supplies keys one step later when a service output depends on them. The selected wiring decides | [SVC-5][svc], [SVC-23][svc] |
| `export request approve{timeout: duration = approval_limit()}(cost: i64) -> response<i64, i64>` | `approve(cost)`: a `response`, its `.request` and its `.outcome`, a `result` | `approve.requests`; reply under both IDs. The default is `1s`. A computed zero or negative default fails at declaration | [SVC-6][svc], [SVC-7][svc] |
| `export request place{timeout: duration = 1s}(order: atomic<Order>) -> response<atomic<Order>, i64>` | `place(order)`: a struct is sent whole, as an `atomic` | `place.requests`; a dictionary of results | [SVC-42][svc], [TYPE-9][types] |
| `export publish audit(event: Event)` | `audit(event)`, which gives nothing | `audit.event`, a dictionary by client; nothing | [SVC-9][svc] |
| `link = wire.status`, `wire.error` | Read the composed call’s members. A temporal branch counts even when inactive. A read with zero calls fails. | no fallback | [SVC-13][svc], [SVC-40][svc] |
| `channel wire(command: str) -> i64` | `wire("go")`, only in an adaptor’s body itself, at most once per adaptor graph. An ordinary `if` or `switch` counts only the chosen branch. A temporal one counts every branch. A loop counts calls per pass, including none for zero passes. | what was sent; the arrivals | [SVC-13][svc], [SVC-40][svc] |

| Write | Get | Rule |
| --- | --- | --- |
| `adaptor`<br>`desk{rate: i64} serves fee { fee = rate }` | An adaptor with options and a graph that assigns the feed. At file scope its name may follow one line break. Its body is a graph’s: `inject clock`, a `state` or a `when` there is refused with `node.in_composition` | [SVC-10][svc] |
| `serves fee, price, approve` | Several, served by that one graph, which assigns each | [SVC-10][svc] |
| `let number = applied(fn(base: i64) => base + members(price.keys), 10)`, `fee = number` | In an adaptor that serves `price`, a function given to a call can read `price.keys`. The call gives a connection, which a `let` can hold and an output can take | [SVC-9][svc], [FN-6][fn] |
| `channel maybe<T>(send: atomic<T>?)`, `adaptor numbers serves maybe<i64> { }` | `maybe<i64>` sends an `i64?`. For a struct, `?` marks an omittable argument. The compiler rejects that instance | [SVC-41][svc], [TYPE-9][types], [TYPE-14][types] |
| `channel picked<const k: i64>(send: ListingFirst<k, atomic<Listing>>?)` with `struct Pick<const k: i64, ...Us> { value: Us[k] }`, `struct ListingFirst<const k: i64, ...Us> { inner: Pick<k, atomic<Listing>, ...Us> }` | The declaration is accepted. `picked<0>` selects the `atomic` that the struct itself writes and is accepted. `picked<1>` selects the one given as an argument and is rejected | [SVC-41][svc], [TYPE-12][types], [GEN-17][gen] |
| `struct HeadPrefix<const k: i64, H, ...Us> { inner: Pick<k, H, ...Us> }`, `channel headed<const k: i64, ...Ts>(send: HeadPrefix<k, i64, ...tuple<Ts, atomic<Event>>>?)` | With `struct Pick<const k: i64, ...Us> { value: Us[k] }`, the key can choose the `i64` before the forwarded pack, so `?` has an ordinary choice. With `atomic<Event>` in place of that `i64` no key has one, and the declaration is rejected with `channel.type` | [SVC-41][svc], [GEN-17][gen], [TYPE-12][types] |
| `struct BothPacks<const k: i64, H, G, ...Us> {`<br>`first: Pick<k, H, ...Us>`<br>`second: Pick<k, G, ...Us> }`,<br>`channel paired<const k: i64>(send: BothPacks<k, i64, atomic<Event>, i64>?)`<br>`struct TwoPacks<const k: i64, ...As, ...Ps> {`<br>`left: tuple<...As>`<br>`right: Ps[k] }`,<br>`channel two_packs(send: TwoPacks<0, i64, list<i64>>?)` | One key selects from two forwarded packs, `i64, i64` and `atomic<Event>, i64`; key 1 has an `i64` in both, so `paired` is accepted. A struct declaring two packs follows both: `TwoPacks<0, i64, list<i64>>?` is accepted, while `TwoPacks<0, i64, atomic<list<i64>>>?` exposes the atomic in `Ps[0]` and is rejected with `channel.type` | [SVC-41][svc], [GEN-10d][gen], [GEN-17a][gen] |
| `struct Firsts<const k: i64, H, ...Us> {`<br>`a: Pick<k, H, atomic<Event>, ...Us>`<br>`b: Pick<k, atomic<Event>, H, ...Us> }`,<br>`channel firsts_head<const k: i64, ...Ts{1:*}>(send: Firsts<k, i64, ...tuple<Ts, atomic<Event>>>?)` | One key selects from two variable-length packs from the same end. Key 0 or 1 is ordinary in both, so the declaration is accepted. With `atomic<Event>` in place of `i64`, the two fields need different offsets from the front and the declaration is rejected with `channel.type` | [SVC-41][svc], [GEN-10d][gen], [GEN-17a][gen] |
| `channel venue(symbols: atomic<set<str>>) -> f64`, `native`<br>`adaptor`<br>`socket{host: str} serves venue` | At file scope one line break may follow each of `native` and `adaptor`. A channel served in C++ has no body here. It is sent a scalar, or a collection, a tuple or a struct of them, each as a C++ value. A token with an offer tells the C++ when the program is done with it ([example](../../examples/venue-link/README.md)) | [SVC-30][svc] |
| `channel exchange(key: tuple<requestor_id, request_id>) -> atomic<Reply>` with `struct Reply { last: request_id? }` | C++ takes the request key and offers the whole reply containing a request ID or null. By default the call takes one whole reply per cycle | [CSVC-6][csvc], [TYPE-9][types], [SVC-16][svc], [SVC-30][svc] |
| `channel wire_changes(send: delta<set<i64>>) -> delta<set<i64>>` | C++ takes and offers a single `set_delta` with the additions and removals. By default the call takes one value per cycle | [CSVC-20][csvc], [TYPE-16a][types] |
| `channel book(symbols: atomic<set<str>>) -> dict<str, f64>` | Of a dictionary, a set, a list, a struct or a nullable, the C++ offers what changed. Offers that wait and change different keys, members, positions or fields arrive as one | [SVC-16][svc], [SVC-30][svc] |
| `bind`<br>`services::office{prices: {"VOD.L": if run_config.start == null { 71 } else { 70 }}} at "venue.b"` | After `inject run_config`, an application option can read the supplied start. An omitted start selects 71. At file scope the target may follow one line break. In a named test keep a bare `bind` and its target on the same line, as in `bind office{prices: {"VOD.L": 71}} at "venue.b"`. The path selects which calls use the adaptor | [SVC-11][svc] |
| `wire("go")` | One arrival a cycle, in order: 1, then 2, then 3 | [SVC-16][svc] |
| `let got = if ready() { relay(number) } else { 0 }`, `let sent = if ready() { relayed() } else { 0 }`, where `relayed` gives what was sent on `relay` | 44 for the number 4: a temporal `if` sends an argument made outside it too. It is one node, so `if ready() { relay(number) + relayed() } else { 0 }` is rejected as a cycle. Parted in two, neither inside another temporal `if`, it runs | [SVC-39][svc], [SVC-40][svc] |
| `burst(wire("go"))` | All that wait, as one list of deltas: 1, 2, 3 | [SVC-16][svc] |
| `burst{max_burst: burst}(wire("go"))` with option `burst: i64 = 2` | At most two arrivals per cycle by default. Only `wire` is called as a channel, even with a channel named `burst` | [SVC-16][svc], [SVC-43][svc] |
| `conflate(wire("go"))` | All that wait, merged; of a scalar the newest: 3 | [SVC-16][svc] |

| Write | Get | In hgraph | Rule |
| --- | --- | --- | --- |
| `status: channel_status`, `events: dict<requestor_id, Event>` | `.not_connected`, `.connecting`, `.connected` or `.failed`; the client that published. A `request_id` is one request | none | [CSVC-4][csvc], [CSVC-6][csvc] |
| `struct Asked { key: tuple<requestor_id, request_id> }`, `one: Asked?` | The request may be null. A present request carries both IDs | none | [CSVC-6][csvc], [TYPE-14][types] |

[csvc]: https://github.com/hhenson/hgl_core/blob/main/spec/services.md
[svc]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/services-and-adaptors.md
[types]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/types-and-values.md
[gen]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/generics-and-operators.md
[fn]: https://github.com/hhenson/hgl_spec/blob/main/spec/language/functions-and-phases.md
