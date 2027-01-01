## CEVAL-1

runner: planned

- Eval uses core's designated replay and record

lowering: partial

- Plans each eval's run once: a core `replay` of each trace, its instance, the inputs held, the target's call over them and core's `record` of its result (`hgl_lower::runs::RunPlan`, #1950). The call takes those inputs as held (`hgl_lower::wire::Held`).
- A generic target with a body gives the replays and the record the types of its signature, with the generic arguments of the call and their completed defaults in place. They are the same where the copy limits decline the target (`run_wiring`, FN-17, #4361).
- An eval of a program given without core is refused (`EVAL_CORE`).
- Left: the forms the `hgraph` entry lists.

hgraph: partial

- Creates an eval entry wired to core's replay and record and binds ordinary const
  arguments for the run. Replay of a recorded trace uses its timestamps and deltas
  (TST-3, TST-5, CEVAL-2).
- Left: Replay and recording require a representable temporal schema (CEVAL-3, CEVAL-4).

## CEVAL-2

runner: planned

- Typed replay entries for present publications; a dense placeholder adds no entry and no run bound

lowering: partial

- An eval's trace is its cells written out, each with its publication, or a recording read as it is, an eval's among them (`hgl_lower::runs::Trace`).
- Left: a trace given to a `signal` input is replayed as the declared signal type, where the pin asks for `replay<bool>` of its ticks (#1286).

hgraph: done

- Builds timestamped replay entries from literal traces, using the run start, dense
  offsets, and silent cells with no event.
- Replays the timestamps and deltas from the recording selected by an `if`, including
  when the branches hold different types with the same delta type. The selected
  recording is checked against the replay start (CTRL-10, TST-5, #4763).
  Tests: `demo.delta_results`.

## CEVAL-3

hgraph: partial

- Replays scalar publications, whole or delta collection entries, and window arrivals as
  their forms require.
- Replays a supported nested dictionary.
- Replays supported concrete struct applications with generic type and value arguments
  (`i64`, `bool`, finite `f64`, enum, and `Type`).
  Remaining schema limits are under TYPE-9 and TYPE-11.

## CEVAL-4

hgraph: partial

- Records independent timestamp and delta pairs, including an empty recording. A cycle
  that only ages a window adds no entry for the window itself. A dictionary
  that ticks on that exit records an empty change (TST-16). A dictionary, a
  list, a fixed list or a tuple that holds a window is read from the store as
  the arrival delta core's `record` keeps (TYPE-11, #2072).
- Records supported concrete struct applications with generic type and value arguments
  (`i64`, `bool`, finite `f64`, enum, and `Type`).
  Remaining schema limits are under TYPE-9 and TYPE-16.

## CEVAL-5

runner: planned

- A fresh run, with its own node state and recording, for each eval; dense results built by TST-6

hgraph: done

- Each eval creates a fresh simulation with its own graph, store and recording.

## CEVAL-6

runner: planned

- A failed run or a missing required recording fails the eval; neither is an empty result
