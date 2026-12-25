# hgl-rust: services, adaptors, sources and sinks

Status: study for the owner. **[P]** proposal, **[I]** inference. Rules read: core `spec/services.md` at 5c2b628 (CSVC), language
spec at 1d946aa6 (SVC, NATIVE), sockets as agreed on 24 Dec (hgl_std#88). Given, not repeated: engine-core v2, node-ir v2,
memory-types, hgraph-patterns, native-port, operations, review adaptors. Run: the bench of section 6 only; no HGL below was
compiled and the Rust of section 3 is a shape (its compiled likeness is the bench). Shared memory: only its seam (section 5).
## 1. What the engine holds for a service
For each service instance: books in `Sched` (reached through `Cx`), one gather node, one post node. For each native adaptor:
one `Connector`. A client is two pieces of its own template, send and receive.

| Form | Client to adaptor | Adaptor to client | Queue |
| --- | --- | --- | --- |
| `feed` | nothing | every client links the adaptor's one endpoint; a late client samples it | none |
| `subscribe` | key book: a count a key; `keys` ticks where a count leaves or reaches 0 | a designation of the key's slot in the adaptor's dict and a watch, as `d[k]`; a key not yet held is watched by key (TIME-10) | none |
| `request` | request book: key `(requestor_id, request_id)`, value, deadline; `requests` ticks | post routes each ticked key to its client; one response a call a cycle, the rest wait in order (CSVC-7, 17, 27) | a client's waiting responses |
| `publish` | publish book: one entry a client while its argument is valid (CSVC-43 to 47) | nothing | none (CSVC-43) |
| `channel` | the input entry: what the call sends, whole, in its cycle (CSVC-20.1, CSVC-33) | arrivals, each a delta of the result type | the only queue: bound `max_pending` |

- **Order** is the root rank, set by `ServicePlan`. Where an output of the adaptor depends on what clients send, the edge is
  a feedback (SVC-23): entries < adaptor's nodes < post < hosts that hold clients < close, which gathers and asks for T + 1 us
  (CSVC-5; one delta at most waits). Where none depends on it, the reply returning through a channel: adaptor's output nodes
  < post < hosts < gather < the nodes that read `keys` or `requests` < the channel's send; no cycle is added (SVC-24).
- **Time-outs** are evaluation time (CSVC-25, 26, 35): the book keeps the deadlines and its node holds ONE hint, the earliest.
  A late reply is dropped by the book (CSVC-14). **Ids** are two counters of the run, never given again; they have no order
  and their text is the implementation's (CSVC-23), so the order clients are built in shows in no value.
- **`Connector<D>`** is CSVC-20 as code. An offer joins the LAST pending arrival where the two do not conflict and that arrival
  is not fixed; arrivals pending as a cycle begins are fixed for it; at the bound nothing is accepted, a delta that would join
  included; room goes to the longest wait, threads and tasks in one line. `conflate` holds one arrival, and one beside it while
  a cycle runs, and refuses nothing (CSVC-11); `burst` takes all up to `max_burst`; a call that is not live makes no cycle due
  (CSVC-19); settings go one a cycle (CSVC-13); a token is given up when the cycle that took its offer ends.
- **Time is given at ingress**: a value from outside gets the evaluation time of the cycle that takes it, and no time of its own
  before (the owner, OPEN.md C14).
- **Back-pressure is the queue and its limits, and never stops a cycle.** Toward the graph: the bound, then refuse or wait: the adaptor's thread parks or its
  task is suspended, and what it does not read is the pressure on the peer. Outward it is a message (`tcp_pressure`).

**Where a service holds an endpoint** (the owner, 25 December; the rule and its mechanism are `references.md` 4.2). Outside a `ref`
parameter or result the runtime holds a designation only as a weak one: place and generation, and no use without the check. The
holder is told when the endpoint goes. What is found by name or key is kept by that name, not by the endpoint, where it may come back.

| Holder | Keeps | When the endpoint goes | When it comes back |
| --- | --- | --- | --- |
| A `subscribe` client | Its key; the weak designation of the key's slot, with a watch | Woken, reads "not valid"; the key is watched | The new slot is taken, and the client samples it (SVC-37) |
| The registry of an adaptor or a link: name or key to the endpoint served there | The name; the weak designation beside it | The designation is cleared in that cycle, the name stays while it is served or asked for | Looked up by the name, a new designation |
| `mesh` (not in version 1), `record` and `replay` by path | As `references.md` 4.2 | | |

A `feed` holds none: its clients are linked at assembly. A `request` book holds clients, not endpoints: their paths, taken out by `Leave`.
Between processes no designation travels: a link has names, keys and values only. An HGL program still cannot store a `ref` (TYPE-12).
## 2. Service calls from inside `map` members: gathered and answered
Given: a child runs inside its host at the host's rank; the order between members is not promised.
1. **Lowering.** `ServicePlan` lists, for each instance, the root nodes whose templates hold a client at any depth, and ranks
   post before all of them and gather (or close) after all of them.
2. **Built.** A member starts inside its host's start: its client takes a `requestor_id` and appends `Join` to the gather list.
3. **Sent.** The send piece, due when its argument ticks, appends `(client, change)` through `Cx`: one change a client a cycle.
   Nothing reads the list while hosts run, so no member sees another member's send of this cycle, every member reads the same
   post, and member order changes no value. A threaded `map` gives each member its own list, joined in slot order (`Cx.outer`).
4. **Gathered.** ONE node an instance folds the list once a cycle: counts into the `keys` delta, requests into the `requests`
   delta with their deadlines, entries of a `publish`. 10,000 members that each call `place(order)` in one cycle: `requests`
   ticks once with 10,000 entries, `outbound` makes one `Msg`, the channel sends once.
5. **Answered.** `place = acks_of(msgs)` ticks with k keys: post looks each up in the book (key to instance and piece), stores
   the response in that client's receive piece and wakes it up its chain of hosts: O(k), not O(clients). For a `subscribe` the
   watch on the slot does it with no book. The host ranks after post, so the member runs in that same cycle.
6. **Removed** (a key leaves the `map`, a `switch` changes): the child's stop appends `Leave` in that cycle: the count goes down,
   the client's requests are cancelled with their waiting responses (CSVC-36), its `publish` entry leaves; no native adaptor stops.
7. **Late.** A member built when its key is already served samples the slot in its first cycle (SVC-37; bench: late client).
## 3. The provider contract [P] (node-ir section 12, item 3)
Files as native-port section 5: `native/rust/<module>.decl.rs`, written by `hgl prepare`, committed and checked;
`native/rust/<module>.rs`, the author's, created once; outside crates in `hgl.toml`. One trait a module: a `fn` for each value
native, an associated type for each native node and adaptor. A missing or mistyped one fails in `rustc` by name (NATIVE-7).
```rust
// from: native fn ema{alpha: f64}(x: f64) -> f64 { inject clock; start; when; stop; }
pub struct EmaOptions { pub alpha: f64 }   pub struct EmaIn<'c> { pub x: In<'c, f64> }   // In: value(), modified(), delta()
pub struct EmaCx<'c> { pub out: Out<'c, f64>, pub clock: Clock<'c> }  // `out` and exactly what the part injects (CAP-1)
pub trait EmaNode: Sized + 'static {                                  // only the hooks the part lists; no `start`: Self: Default
    fn start(o: &EmaOptions, cx: &mut EmaCx<'_>) -> Result<Self, Failure>;
    fn when(&mut self, i: &EmaIn<'_>, cx: &mut EmaCx<'_>) -> Result<(), Failure>;
    fn stop(self, cx: &mut EmaCx<'_>) -> Result<(), Failure>;
}
// from: export native adaptor fix_socket{host: str, port: i64} serves fix_channel    (channel fix_channel(send: Msg) -> atomic<Msg>)
pub struct FixSocketOptions { pub host: Str, pub port: i64 }
pub trait FixSocketAdaptor: Sized + 'static {
    fn start(o: &FixSocketOptions, out: Connector<Msg>, io: &Io) -> Result<Self, Failure>;
    fn when(&mut self, sent: Sent<'_, Msg>) -> Result<(), Failure>;   // only where the channel has a parameter: value and delta
    fn stop(self, by: Deadline) -> Result<(), Failure>;
}
impl<D> Connector<D> {                                                // the engine's, for both styles: Clone + Send + Sync
    pub fn try_offer(&self, d: D) -> Result<(), Refused<D>>;          // at once, any thread; try_offer_with(d, token) the same
    pub fn offer_blocking(&self, d: D) -> Offered;                    // parks an adaptor's thread; refused on the graph's thread
    pub fn offer(&self, d: D) -> impl Future<Output = Offered>;       // suspends a task of the loop
    pub fn set_status(&self, s: Status);  pub fn set_failed(&self, e: Error);  pub fn end_failed(&self, e: Error);
}
```
- A node's `Self` is its memory: stored in the frame as any piece (`place<T: Stored>`), made by `start`, consumed by `stop`.
  `Work::Provided(Hooks)` is these three functions, called with no indirection; its facts stay at their most careful. `Err`
  fails the node as an HGL node fails (ERR-17.5); a panic is an engine fault and every `stop` runs (engine-core, decision 6).
- `Io` (review adaptors A9): `spawn`, `thread`, `sleep`, sockets, files; all its time is engine time. DESIGN.md section 3
  calls the graph-to-adaptor side `Connector`; core's connector is the other side (CSVC-9), and the name here follows core.

| CSVC-9 asks | Kept by |
| --- | --- |
| Made once an instance, options fixed; `stop` at most once a `start` | `start` is the constructor, options by `&`; `stop(self)` consumes the value; a reset's `start` makes a new one (CSVC-13, 42) |
| `start`, the input entry, `stop` one at a time; none may block (item 2) | `&mut self` and `self`, called on the graph's thread only. Blocking cannot be prevented on one thread: timed and named (section 4) |
| Offers and settings from any thread; no waiting offer on a thread in `start`, entry or `stop` (item 3) | `Connector: Send + Sync`; `offer_blocking` there returns `WouldBlockTheRun`; a task's `offer().await` suspends it instead [I, section 7] |
| A closed instance takes nothing (CSVC-31); not told the form (item 5); no handle to HGL (item 6) | An open flag under the connector's lock; the form is the engine's side; `Self` never leaves the adaptor |

**Worked example.** HGL in today's syntax, after the model of services-and-adaptors.md; bodies of value functions left out.
```hgl
export feed ticks() -> atomic<Tick>                                    // a source
channel tick_link() -> atomic<Tick>
export adaptor tick_feed serves ticks { ticks = tick_link() }
export native adaptor vendor_ticks{session: str} serves tick_link      // its part: start; stop;
export publish audit(line: str)                                        // a sink
channel audit_link(send: atomic<list<str>>)
export adaptor audit_file serves audit { audit_link(lines_of(audit)) }
export native adaptor file_lines{file: str} serves audit_link          // start; when; stop;
export request price{timeout: duration = 1s}(ask: atomic<Ask>) -> response<atomic<Ask>, f64>     // request and reply
channel pricer_link(send: Asks) -> atomic<Replies>                     // both carry each request's key (SVC-9)
export adaptor pricer serves price {
    let replies = burst(pricer_link(asks_of(price.requests)))
    price = answers_of(replies)
}
export native adaptor pricer_socket{host: str, port: i64} serves pricer_link   // start; when; stop;
```
```rust
pub struct VendorTicks { thread: io::Thread }                          // source: a vendor's library on its own thread
impl VendorTicksAdaptor for VendorTicks {
    fn start(o: &VendorTicksOptions, out: Connector<Tick>, io: &Io) -> Result<Self, Failure> {
        let session = o.session.clone();
        Ok(VendorTicks { thread: io.thread("vendor_ticks", move |quit| {   // named; a panic is caught at its top
            let mut feed = vendor::open(&session);                         // may block: it is not the graph's thread
            out.set_status(Status::Connected);
            while !quit.is_set() { if let Some(tick) = feed.next(POLL) { out.offer_blocking(tick); } }   // waits for room
        })})
    }
    fn stop(self, by: Deadline) -> Result<(), Failure> { self.thread.join(by) }   // asks it to quit, joins until `by`
}
pub struct FileLines { file: io::File }                                // sink: the proactor writes, the entry only queues
impl FileLinesAdaptor for FileLines {
    fn start(o: &FileLinesOptions, _: Connector<Never>, io: &Io) -> Result<Self, Failure> { Ok(FileLines { file: io.append(&o.file)? }) }
    fn when(&mut self, sent: Sent<'_, List<Str>>) -> Result<(), Failure> { self.file.write(lines(sent.value)) }   // Err past max_unsent
    fn stop(self, by: Deadline) -> Result<(), Failure> { self.file.close(by) }    // flushes until `by`, then says what is unsent
}
pub struct PricerSocket { asks: io::Sender<Asks> }                     // request and reply: one task owns the socket
impl PricerSocketAdaptor for PricerSocket {
    fn start(o: &PricerSocketOptions, out: Connector<Replies>, io: &Io) -> Result<Self, Failure> {
        let ((asks, mut queued), io2, host, port) = (io.queue(), io.clone(), o.host.clone(), o.port);
        io.spawn("pricer_socket", async move {
            let Ok(mut stream) = io2.connect(&host, port).await else { return out.end_failed(Error::new("pricer.connect")) };
            out.set_status(Status::Connected);
            while let Ok(event) = io2.either(queued.next(), read_replies(&mut stream)).await {
                match event { Left(asks) => stream.send(encode(&asks), false), Right(replies) => { out.offer(replies).await; } }
            }
            out.end_failed(Error::new("pricer.lost"));                 // its own terminal `failed` (CSVC-40); a reset starts it again
        });
        Ok(PricerSocket { asks })
    }
    fn when(&mut self, sent: Sent<'_, Asks>) -> Result<(), Failure> { self.asks.send(sent.value.clone()) }
    fn stop(self, _: Deadline) -> Result<(), Failure> { Ok(()) }       // the engine cancels the task and ends its streams
}
```
The native code knows nothing of requests: the key travels in `Asks` and `Replies`; time-out, cancelling and routing are the
book's. A channel with no result has a connector with no offer (`Connector<Never>`): status and terminal `failed` only.
## 4. Start, stop, failure
- **Start.** Admission, building, then every node starts in rank order (a child inside its host's start), then each native
  adaptor's `start` in `bind` order (CSVC-18). An instance is open from that call (CSVC-31); an earlier offer is refused. A
  `start` that fails fails the phase: those started are stopped in reverse, those not reached are never called (CSVC-9.4).
- **Stop.** Adaptors first, in reverse `bind` order, before any node (CSVC-18): the instance closes (a waiting offer returns
  `Closed`), then `stop(self, by)`: tasks are cancelled where they wait, streams flush until `by` and then abort, threads are
  joined until `by`, a setting (review A7); one that has not returned is reported and left. Then nodes stop in reverse rank.

| What happens | Effect | By |
| --- | --- | --- |
| `start`, `when` or `stop` returns `Err`, or panics | The run fails in that phase and names adaptor, channel, path; a panic is caught at the call [I] | CSVC-30 |
| A panic in a task or an adaptor's thread | Caught at its top: `end_failed("native.panic: ...")` [P code]. The instance closes, `stop` is called, the graph goes on; a reset may start it again. A link that flaps ends the same way (CSVC-34) | CSVC-40, 42; review A5 |
| A poll or an entry that blocks | It cannot be interrupted on one thread. Each is timed; past the budget (a setting) it is named in the log and counted; a watchdog thread reports a loop that has not turned [P] | review A3 |
| A vendor's code brings the process down | No defence inside the process: such an adaptor runs in its own process behind a link | section 5 |

**The three P1 of review adaptors.**
- **A1, a busy graph starves the sockets.** One turn of the loop: (1) the kernel is entered ONCE, to submit what is queued and
  take what is done; it waits there only when no cycle is due and no task is ready, until the next hint; (2) one pass over the
  tasks; (3) arrivals are fixed and one cycle runs if due. A completion waits one cycle and one pass at most, busy or not.
  Bench: 200 cycles back to back, the reader's task had its pass before each. The kernel half is rt-proto's to show.
- **A2, unsent bytes lost at the peer's end.** The two directions end apart. The peer's end is an arrival with `last: true`
  and ends reading only; what we queued is still sent, then our own `last`. A stream is over when both have ended or on an
  error, and `Ended { error, unsent }` says what was not sent. `stop` flushes with our `last` until the deadline, then aborts
  and reports. A link does the same one level up: an END frame after the last cycle is a clean close (`not_connected`); no END
  is `failed`, `link.peer_lost` [P codes]. Bench: both, and nothing sent before an END is lost.
- **A3, a task that wakes itself.** A pass polls each task that was ready when it began, once; a later wake is for the next
  pass, after the cycle. Bench: such a task is polled once a turn (200 of 200) and delays neither the cycle nor `stop`.

Its P2 taken as written: one fold a stream a cycle, the `Io` trait, bytes by value, a task's `sleep` on engine time (bench).
## 5. Between processes: the seam only
**Seam [P].** A link is a queue with one writer: `QueueWriter { append(bytes) -> seq, mark_image(seq), epoch() }`,
`QueueReader { poll(waker, see) -> Message | Empty | Lost, wait(most) }`, opened with the text of the type's definition.
Frames are `[kind][epoch][writer's evaluation time][body]`; kinds: IMAGE (a whole value), DELTA (one cycle of the writer), END.
TCP and the shared-memory log both fit; of shm-proto's log it asks one word more, the seq of the last image. In place:
memory-types' `plain` rule; the bench reads a delta of `dict<str, f64>` where it lies after one check of offsets and text and
copies a key only where the result does not hold it. Ids, windows, signals, handles and `any` do not travel [I].
**HGL today.** No rule lets a client call a service of another run. The bridge is a pair of adaptors over generic channels
(SVC-3b, SVC-35): one program for TCP and shared memory, another application. Library `link` and its names are [P]:
```hgl
adaptor quotes_from_peer serves quotes {                         // in the reading process; the writing one is its mirror image
    link_out<set<str>>{path: "quotes.keys"}(quotes.keys)
    quotes = conflate(link_in<dict<str, f64>>{path: "quotes.prices"}())
}
bind link::tcp_reader<dict<str, f64>>{host: "10.0.0.5", port: 7001} at "quotes.prices"   // or link::shm_reader<...>{name: "quotes.prices"}
```
| Question | Answer | Bench |
| --- | --- | --- |
| Discovery, versions | The name or address in the `bind`, nothing dynamic (launch replaces no option of a `bind`, SVC-11.6). The definition's text is compared at open; another one: terminal `failed`, `link.definition`, naming both | queue, TCP |
| Start order; a reader dies | Free: the reader is `connecting` until a writer has written an image. The writer never waits for a reader | yes |
| Writer dies, ends, starts again | Dies: `failed`, `link.peer_lost`; values stay valid and the adaptor's graph decides (CSVC-4.3). Ends in order: `not_connected`. Again: a new epoch begins with an image: ONE tick, which also removes what the new writer does not hold | killed process |
| Late reader; reader overtaken | It folds from the last image to the tail it saw when it began: its first tick is the present value, once, whatever the form (`conflate` and `burst` are the reading adaptor's; the wire knows neither). Overtaken: `failed`, then the same | 3 forms |
| Time and cycles | Promised: the order within one queue; a cycle of the writer is one frame, never half. Not promised: equal evaluation times, an order between two queues, cycle counts (the reader collapses), reader time after writer time. The writer's time travels for tools only | |

**Simulation and replay.** One run cannot hold two instances of one service at one path, so a system is several runs under
one virtual clock, each link simulated with a latency figure, order fixed by (time, process, queue, seq). Bench: the same
system twice gives the same ticks at the same times; another latency, other ticks and the same last value. Replay: the kept
queues and the arrival log `(T, channel, count taken)` of each process (engine-core L8), replayed below the form.
## 6. Proof
A bench program outside the repository (Rust, std only, 2,800 lines), run as
`memcap 16G timeout -k 10 300 cargo test -j 12`: 19 tests, all pass.

| Shown | Test (tests/proof.rs unless named) |
| --- | --- |
| Collapse: join the last where no conflict; fixed while a cycle runs; nothing at the bound; room to the longest wait. `conflate` holds one and refuses nothing. A token is given up once, when its cycle has ended | five |
| Every form shows only values the publisher had, never an earlier one, and ends with its last (4 forms, 40 seeds each, bound 8). A delta read in place; a frame that lies is refused. A late process and a late client first tick once with the present value | three |
| Writer restart, reader overtaken, another definition (queue and TCP handshake), an end in order. Thread and task adaptors give the same ticks. A slow poll is named; a panic in a task or thread ends the adaptor, the graph still runs. A1 and A3 on the stand-in loop. Two runs repeatable under one virtual clock | eight |
| Two real processes over loopback TCP: late first tick, kill, restart at the same address, clean end | tests/two_processes.rs: 3 forms, both styles |

Scope: a stand-in loop and connector written for this study, not the engine, and no kernel proactor; debug build; nothing
timed. The 16 of proof.rs ran 15 times with one result; the 3 live ones twice, and once by hand. No mutation run was made.
## 7. Rules that do not fit a Rust target or several processes; what is missing
| Rule | Misfit | Smallest change |
| --- | --- | --- |
| CSVC-9, items 2 and 3 | "One waits for room" assumes a thread; a task runs on the graph's thread between cycles. "May not block" has no stated effect; the illustration is C++ only | Add: an offer that waits may suspend a task of the run's loop, and never waits inside `start`, the entry or `stop`; a target may report an entry that blocks |
| CSVC-20.1 | The entry is given the value whole; a sink of a large dict needs the change | Target contract only: the entry gets value and delta |
| CSVC-14; SVC-11.6 | Ids are unique "of one run"; an address is fixed in the application's source | Decisions 5 and 2 |
| SVC-28, CSVC-8 | Simulation starts no native adaptor, and a channel served in HGL gives one arrival a cycle, never a burst | A rule for a simulated link (decision 6) |

Missing: a rule for the identity of a run and for several runs; codes of a link and `native.panic`; a peer's end in order
against its loss; a conformance pack for the connector (a script of offers and cycles with expected ticks, for both targets).
## 8. For the owner
1. **Reaching a service of another process.** `quotes("ABC")` in B, the prices in A. a) hand-written link adaptors (section 5),
   today's syntax, a library `link`; b) a new application statement that makes both ends from the interface. Recommended: a) now.
2. **Where the address is chosen.** `bind link::tcp_reader<...>{host: "10.0.0.5", port: 7001}` fixes it in source (SVC-11.6). a) one
   application a deployment; b) launch may replace an option of a `bind`; c) HGL names the link only (`{name: "quotes.prices"}`),
   the address is in the run's configuration. Recommended: c).
3. **What a late or restarted reader sees first.** After 300 cycles of the writer: a) one tick with the present value (after a
   restart it also removes stale keys); b) every kept delta, one a cycle; c) nothing until the next change. Recommended: a).
4. **Time across processes.** A's cycle at 10:00:00.000100 sends a price; B takes it in a cycle at its own time. a) each has its
   own evaluation time, only the order within a link is promised; b) B's cycle takes A's time (two writers need a rule). Recommended: a).
5. **Requests across processes.** `place(order)` in B answered in A: the key `(requestor_id, request_id)` is B's alone. a) ids do
   not travel: the link adaptor sends a number of its own and keeps the table; b) ids unique across runs. Recommended: a).
6. **A test of a system.** Two applications, one link, 250 us of latency, an expected tick in B. a) a manifest of the tool, under
   one virtual clock; b) new `test` syntax for several runs. Recommended: a) first; either way a rule for the simulated link.
