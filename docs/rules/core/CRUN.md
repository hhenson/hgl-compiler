## CRUN-1

runner: planned

- A run of one entry with its `const` arguments under the configuration it is given: built, started, evaluated and stopped once

hgraph: done

- Each run builds a fresh graph and starts and stops it in simulation or real time,
  including when the time interval contains no cycles.

## CRUN-2

lowering: done

- An eval's bounds are the entries of `eval{...}` in the order written and the injected `run_config` for the fields they leave out (`hgl_lower::runs::Bounds`).
- An application's are every field of the `run_config` it injects, or none where it injects none.

hgraph: done

- Resolves inclusive start and exclusive end from the supplied configuration, including
  length and defaults, and refuses simultaneous end and length before graph
  construction, before an entry argument is evaluated, held or not (#2078).

runner: planned

- `start` inclusive and `end` exclusive; what a null `start` and a null `end` mean in each mode.

hgl-rust: partial

- Checks simulation bounds, literal or computed, before wiring. A length gives an exclusive end and conflicts with a supplied end.
  The engine and test host share the exclusive ceiling even with no end (#3797).
  An integration test's bare `run` uses the wall clock. Omitted bounds come from the
  `run_config` injected by the integration test (RUN-6).
  The real-time driver waits for an explicit end even when no cycle can run (#4825).

## CRUN-3

hgraph: done

- Uses the runtime's microsecond cycle resolution and sentinel bounds. Dense traces use
  the same smallest step.
- A start before the earliest start or an end after the latest end fails with
  `run.bounds` before graph construction and entry argument evaluation (#2078).
- A negative length that would end before year 1 still runs zero cycles (#3227).

runner: planned

- Evaluation time constant in a cycle and later in each by a microsecond or more; the earliest start

hgl-rust: partial

- A start at or after `latest_end` with no end runs startup and shutdown without a cycle.
- Checks the range of bounds and stops before the latest end even without a stated end. An instant in a trace counts from the start that the run has, written out or not (TST-7).
- A duration window schedules its oldest arrival's exit one microsecond
  past the maximum age, excluding deadlines at or beyond `forever` (#3798).

## CRUN-4

runner: planned

- Simulation runs each cycle without waiting and ends when nothing is scheduled; the same run gives the same publications

hgraph: done

- The application and eval hosts use the SDK simulation clock and run until the next
  work is beyond the end or the schedule is empty.

## CRUN-5

runner: planned

- Real time runs a cycle when the host clock reaches it

hgraph: done

- The application and integration hosts use the real-time clock to wait for scheduled
  work and run due cycles.

hgl-rust: partial

- By hand, `hgl_io::Loop` waits once for the next wake or TCP completion. An absolute wall timer shares the socket wait on Linux and macOS. `Driver::RealTime` catches up one cycle a turn (#3578).
- The test host runs a generated `run` in real time and sleeps until each wake.
- The driver waits for an explicit end after the last legal cycle. Overdue wakes scheduled before the end still run (#4825).

## CRUN-6

runner: planned

- Every node that started is stopped, in reverse; a failure names its node and phase, and the run has no output

hgraph: partial

- The host stops the graph on success or failure and returns no result for a failed run.
  It preserves captured failure provenance for the supported hook phases and
  tags graph wiring failures with the construction phase and HGL raise site.
- Left: Cleanup errors use the runtime's failure report.

hgl-rust: partial

- On shutdown, every live tree or ordered reduction step stops even if
  another panics. The first panic names the reduction and stop phase
  (#3796). Emitting reductions remains open.

## CRUN-7

runner: planned

- One store for a run, which holds what its application put there when the graph is built; nothing outside the program puts a value there

lowering: done

- Has each branch name the run's one store under every name the graph around it gives it, apart from its configuration (`hgl_lower::selection::Captures::stores`); `a_branch_binds_the_store_under_each_name`.

hgraph: done

- Creates one store for a run, populated by the application before graph construction,
  and executes its wiring-time store calls in order.
- The store calls of every branch and mapping child act on the same run store,
  once, before the run (FN-3, FN-9, CAP-6, #2429).

## CRUN-8

analyser: done

- A `"run.output"` key the text fixes is rejected (`store.reserved_key`),
  including where a call supplies a fixed `const` argument or generic
  value (CAP-6).
- Fixed aliased parameters and acyclic selected-candidate routes reject
  in source, or at the build when a computation supplies the key (CAP-6).
- Forwarding follows concrete instances: revisiting one declaration with
  different types on a finite route still checks the computed key at build.
- A helper outside a cycle that also formats its key is the run's on the
  cycle's route; a fixed route through the same helper still rejects in
  source (CAP-6, #877).

lowering: partial

- Gives the inputs an application's run has already evaluated, which its entry call takes as held (`hgl_lower::wire::Held`).
- Plans core's `record` of the entry's result, an eval's or an application's, and its instance (`hgl_lower::runs::Record`); none for an entry with no result.
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Adds recording to a result-bearing entry and retrieves the timestamped deltas after
  stop. Outputless entries have no recording.
- An application reads the recording with the types test eval uses (TST-16): an atomic
  struct whole, a window by its arrival (TYPE-16a) and a dictionary of windows with
  core's delta type (TYPE-11), so the exact `store.key_type` check holds (#1346).
- The recorder may write the run's key through `_store_put`. Other calls check the key (CAP-6).
- A program's key that names the recording key fails with
  `store.reserved_key` at its store operation, and earlier as the graph is
  built or the node attaches where those fix it (CAP-6).
- Left: Unsupported record types follow CEVAL-4.

runner: planned

- The run's output, a `list<tuple<datetime, delta<T>>>` recorded under the run's own key
