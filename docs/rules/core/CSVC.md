## CSVC-1

hgraph: partial

- Channel arrivals never join an active cycle, preserve arrival order per instance, and wake real-time runs.
- The runtime library's part (`channels.h`): the wake of a real-time run, and a cycle for what one leaves pending. Native instances share one cutoff for concurrent offers. All locks are released before a `stop` that begins with the cycle (CSVC-42), which may offer another an arrival.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: a cycle one smallest step later for what a cycle leaves pending (CSVC-12).

hgl-rust: partial

- By hand, `hgl_io::Loop` admits a bounded batch of completions to a root source in the next cycle, at the scheduled time when a wake is due (#3578). No channels or connector yet.

## CSVC-2

hgraph: done

- Native adaptor connector queue holds pending arrivals per instance bounded by `max_pending`.
- The runtime library's connector (`connector.h`) holds the queue, and its bound with both forms of offer.
- `emit/channels.rs` writes what uses it.

## CSVC-3

hgraph: partial

- Channel call takes pending arrivals as the cycle begins and publishes its result in that cycle; `burst`'s list holds deltas.
- The runtime library's part: what a cycle takes is marked as it begins, and `take` publishes it in the plain, `burst` and `conflate` forms, a delta of any result type as that change.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: each form, with deltas of every result type.
- Left: item 3, under `conflate`, of the results that CSVC-11 names (#2026).

## CSVC-4

analyser: partial

- Binds the `channel_status` enum. `wire.status` in the calling adaptor is a connection of it (SVC-17, SVC-48).

hgraph: partial

- Publishes and maintains `channel_status` per channel instance.
- The runtime library's part: the nodes `status` and `status_error`.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: its status, and the error beside a `failed`.

## CSVC-5

hgraph: done

- `services.h` carries `keys`, `requests` and responses across a feedback in the next cycle, which it schedules only where something crosses.
- Item 6: carries the dictionary of a `publish`, a window's times shifted by the one step (`crossing.cpp`).
- The arrivals of a channel are CSVC-12's.

hgl-rust: partial

- The hand-wired subscription schedules one wake for a nonempty key delta. Other forms and generation remain.

## CSVC-6

analyser: done

- Binds the distinct native types `requestor_id` and `request_id`. Adaptor members are tracked under SVC-9.

hgraph: done

- `services.h` gives each client a `requestor_id` and each request a `request_id`, keeps a key that one client leaves as another joins, and drops an outcome for a key no longer outstanding.
- A nullable struct can hold a required request key or either ID (TYPE-9, TYPE-14, #2854).
- An atomic struct can hold a nullable service ID. The native channel fixture checks present and null request IDs beside a nullable integer (TYPE-9, TYPE-14, SVC-30, #2867).

hgl-rust: partial

- The hand-wired book coalesces joins and leaves of keys of any key type. Request tracking and generation remain.

## CSVC-7

analyser: done

- Binds `response<Req, Resp>` with fields `request: Req` and `outcome: result<Resp, error>`. Request calls are tracked under SVC-7.

hgraph: done

- `services.h` delivers each reply or time-out, field by field, at most one in a cycle to a call. A request that is an atomic struct is one endpoint of the `response` (#2593).

## CSVC-8

hgraph: done

- Runs an adaptor that calls no channel, and a channel that an HGL adaptor serves, alike in simulation and in real time.

## CSVC-9

hgraph: partial

- Instantiates a target native adaptor once per served channel instance with direction-specific entry and offer hooks.
- The runtime library's part: one adaptor for each instance, its input entry and its offers.
- `hgl prepare` writes the provider's header, and `emit/channels.rs` what serves an instance with it. A value of a struct or an enum is made anew where it crosses.
- An offer is a delta of the result type, made the program's before it is queued. A closed channel makes nothing of one.
- Item 9: an offer may come with a token (`connector.h`), let go with no lock held once the cycle that took the arrival has ended for every instance, as the call returns where the offer is no arrival, and by the run's stop at the latest. Those let go together go in the order of their offers, which core does not say (#2831).
- Left: item 7 for a generic native adaptor (#3145).

## CSVC-10

hgraph: done

- A native adaptor without `max_pending` defaults to a bound of `10_000` pending arrivals.
- The runtime library's default.
- `emit/channels.rs` writes what uses it.

## CSVC-11

hgraph: partial

- A `conflate` channel call holds at most one pending arrival as each cycle begins, merging newer arrivals.
- `arrivals.h` merges offers to a native adaptor's channel as they arrive. Mergeable offers produce at most two deltas for removals and updates, and a third that adds a dictionary's key whose entry was set and then lost its last part (TIME-7, #5955), published in one evaluation (END-5). Sets and dictionaries publish the net change alone (CSVC-3, item 3). See the remaining list and structured dictionary cases below.
- Consecutive size-only drops from an unknown list size share one step with a saturating count, including inside a nullable list (TYPE-16e.3). Other drops from an unknown size stay separate. An offer also stays separate when a list cannot take it (TYPE-16f), when it removes a part of a nullable struct, tuple or list after an offer set a value in it (TYPE-16i, #6019), or when a growing-list resize or growth inside a nullable leaves no value where an earlier offer could clear null (TIME-7, #6019). Consecutive valid removal-only offers to a nullable merge into one step, and a valid nullable delta that sets no part leaves a preceding null in place (TIME-7).
- A struct field or tuple position removal stays separate from updates when the offers do not establish whether its growing list had a value. A list offer removing a position whose type can retain a growing list's size stays in its own publication step, so the removal sees the value left by preceding offers. Consecutive valid removal-only offers share a step that removes their combined set of positions. Identical consecutive removals also share a step through struct fields, tuple positions and dictionary entries (TYPE-16h.6).
- A delta removing an unknown struct field or an out-of-range tuple position stays separate so publication reports the removal error, including inside nullable composites (TYPE-16i.4–5).
- Partial updates to a nullable struct, a nested nullable field among them, merge into one delta (TYPE-16, #3227). One to a nullable that has no value is valid and gives a value to the fields it names alone (TYPE-9). So where a later offer of the batch removes its key, position or field, no missing payload is there to report. A growing list keeps the size that the update gave it, with no value at the position (TYPE-16e.4, TYPE-16e.6, #4117).
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: merges deltas of every result type, and keeps what is assigned while a candidate waits beside it. Where every call is a `conflate`, it merges the arrivals of the earlier cycles as they arrive, by `arrivals.h`, and holds one made in the cycle beside them: of a scalar or an atomic the last alone, and of a structured type what the deltas come to. A delta that stays separate above does here too, and is held until the call takes it.
- Left: the net change alone of a list, and of a dictionary whose entries are structs, tuples or lists (#2026).

## CSVC-12

hgraph: done

- `service_channels.h`: an arrival is pending from the end of the cycle it is made in, unbounded, and a cycle one smallest step later is scheduled while the call is live and one is pending.

## CSVC-13

hgraph: done

- Delivers each status setting in order, one per cycle, waking real-time runs on native adaptor settings.
- The runtime library's part: one setting in a cycle, its wake, and a reset.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: each setting in the next cycle, and no reset.

## CSVC-14

hgraph: done

- `services.h` counts both ids over the run, whatever the interface and instance. Two equal calls are two clients, and a child built again is a new one.

## CSVC-15

hgraph: done

- The entry leaves `requests` one smallest step after its response is taken (`services.h`).

## CSVC-16

hgraph: done

- `services.h` gives a timed-out request an `error` with the code `request.timeout`.

## CSVC-17

hgraph: done

- `services.h` delivers the responses that wait for a call one in a cycle, in the order their requests were sent.

## CSVC-18

hgraph: done

- Calls native adaptor `start` after graph start and `stop` before node stop on teardown.
- The runtime library calls both, around the nodes of the run's graph.
- `emit/channels.rs` writes what uses it.

## CSVC-19

hgraph: partial

- A non-live channel call in an unselected branch takes and sends nothing in that cycle.
- The runtime library's part: a call is live while its child is, whether or not its result is read.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: what a call that is not live leaves pending, sends and takes.

## CSVC-20

hgraph: partial

- A native adaptor's queue collapses deltas as it fills; no take merges. The whole-value test is of a send only.
- CSVC-20.7: `emit/provider/adaptors.rs` and `emit/channels.rs` pass a delta value in either direction with its own change shape, including a dictionary of window samples. The provider still excludes tuple deltas and generic structs.
- The whole-value test of a send.
- The runtime library's queue (`arrivals.h`): an accepted delta of a dictionary, a struct, a set or a list joins the last pending arrival where they name no part in common and no cycle under way fixes it, an offer that waited for room as it is let in. At the bound none is accepted.
- `emit/channels.rs` writes what uses it for a native adaptor, and gives the queue the form of the result, by which it joins.
- Of a channel that an HGL adaptor serves: an arrival is the delta of its tick, and is joined with no other. An argument is sent where it is readable whole.

## CSVC-21

hgraph: planned

- Leaves status management to the native adaptor without run-generated status changes.

## CSVC-22

hgraph: done

- Publishes `not_connected` at graph start for a native-served channel instance.
- The runtime library's part.
- `emit/channels.rs` writes what uses it.

## CSVC-23

analyser: done

- Resolves `convert<str>` for both IDs. Neither has ordering, arithmetic or conversion to the other.

hgraph: done

- `services.h` gives both ids equality, a hash and a text.
- A connection of an id is hgraph's `TS` of it, and a struct holds one as a field, a request's key among them (#2832, TYPE-9).

## CSVC-24

hgraph: done

- `keys` and `requests` are valid and empty in the first cycle (`services.h`).

hgl-rust: partial

- The hand-wired keys input starts valid even without clients. Requests and generation remain.

## CSVC-25

hgraph: done

- `services.h` schedules the cycle a time-out is due in, from the time of the request. The entry leaves as that cycle begins, and one due before it would cross a feedback never joins.

## CSVC-26

hgraph: done

- In one cycle, removal of the client wins over a reply, and a reply over a time-out (`services.h`).

## CSVC-27

hgraph: done

- Core's table of responses that wait is a test of `services.h`. A pass that a `capture` ends before the call is reached delays its response by a cycle and loses none.

## CSVC-29

hgraph: done

- `services.h` holds a client's key while its argument is valid.

hgl-rust: partial

- Hand-wired subscriptions release invalid arguments and sample on rejoining. Window samples and generation remain.

## CSVC-30

hgraph: done

- Propagates native adaptor `start`, input-entry and `stop` failures with adaptor and channel context.
- The runtime library's part: the failure names the adaptor, the channel, any supplied path (including `""`) and the phase.
- `emit/channels.rs` writes what uses it.

## CSVC-31

hgraph: done

- Tracks native-served instance open/closed lifetime between `start` and `stop` or `start` failure.
- The runtime library's part.
- `emit/channels.rs` writes what uses it.

## CSVC-32

hgraph: done

- `services.h` publishes each entry once, as it joins.

## CSVC-33

hgraph: partial

- Retains a separate last-sent connection per instance of a channel with a parameter.
- The runtime library's part: a send is given where publishing it over the last one given is a tick. A scalar and an atomic are given each time, equal or not, and the last is kept only for a type that may not tick.
- `emit/channels.rs` writes what uses it for a native adaptor.
- Of a channel that an HGL adaptor serves: one connection of what is sent, which a value that changes nothing does not tick.

## CSVC-34

hgraph: done

- Bounds pending status changes by `max_status_pending` (default 100) and stops on overflow.
- The runtime library's part, with its default.
- `emit/channels.rs` writes what uses it.

## CSVC-35

hgraph: done

- A request is answered as its response is taken, and its time-out is then no cycle (`services.h`).

## CSVC-36

hgraph: done

- Removing a client cancels every outstanding request of it, one due in that cycle included, and drops the responses that wait (`services.h`, core's tables).

## CSVC-38

hgraph: done

- `service_channels.h`: delivers a setting one smallest step after it is made.

## CSVC-39

hgraph: partial

- Drops offers and HGL assignments to an instance named by no channel call.
- The runtime library drops the offers of a native adaptor.
- `emit/channels.rs` writes what uses it for a native adaptor.
- What an HGL adaptor assigns to such an instance makes no arrival.
- An instance whose call an ordinary value leaves out, of the root graph or of a child, drops them too, whatever serves it.

## CSVC-40

hgraph: done

- Two terminal `failed`s, the guard's and a native adaptor's own: a terminal `failed` discards queued settings, drops sends while closed, keeps prior arrivals pending, and starts a later reset with an empty status queue.
- A native adaptor's own terminal `failed` and the one of `CSVC-34`, in the runtime library.
- `emit/channels.rs` writes what uses it.

## CSVC-42

hgraph: done

- Specifies when `stop` and a reset's `start` run around a terminal `failed` and how cycle-of-reset sends and `CSVC-33` connections behave.
- The runtime library's part: `stop` and a reset's `start` run as the cycle ends.
- `emit/channels.rs` writes what uses it.

## CSVC-43

hgraph: done

- Assigns each `publish` client a `requestor_id` (`CSVC-14`, `CSVC-23`) and holds no queue, bound or drop for published values; undelivered feedback values at run end are dropped.

## CSVC-44

hgraph: done

- Gives an adaptor serving a `publish` a `dict<requestor_id, T>` valid and empty at graph start, whose entries tick with their clients' arguments. A join samples each window in the argument (TYPE-11).

## CSVC-45

hgraph: done

- Gives a `publish` client an entry while its argument is valid: joining with what it holds (including on build if already valid), leaving on invalidation or removal, and keeping its `requestor_id` if it rejoins.

## CSVC-46

hgraph: done

- Delivers joins, ticks and removals of a `publish`'s dictionary in the same cycle, or one cycle later across a feedback (`CSVC-5`) with no merging, dropping deltas past run end; a `rolling_window` crosses as `CSVC-5` item 6 says. Feedback visits changed clients, including silent dictionary key changes (SET-1), and samples all clients on rebind.

## CSVC-47

hgraph: done

- Emits only the removal, never a tick, when an entry of a `publish`'s dictionary leaves in a cycle.
