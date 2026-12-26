# Scheduling comparisons with hgraph 0.9.41

Cases for [OPEN.md, part D](../../../../docs/design/hgl-rust/OPEN.md#d-the-list-of-differences-from-hgraph)
from the source audit in #2930, tracked in #3210. These observations await
validation. They add no expected cells to `hgraph.txt`.

| Probe | hgraph or hglrt | Hand-wired Rust engine |
| --- | --- | --- |
| Ask for a tagged wake at +2us and an untagged one at +5us, then call `un_schedule(scheduler)` | Wakes at +5us (#2145) | Wakes at +2us. Only the untagged wake is cancelled (CAP-4, CAP-8). See also `book` in [waits.hgl](waits.hgl) with inputs `1 _ 4`. |
| Read `clock.cycle_time` in a late cycle or after UTC jumps | Wall time minus evaluation time, floored at zero | Elapsed steady time since the cycle began (CAP-8). See [given.rs](../graph/given.rs), `a_clock_tells_the_time_of_its_run`. |
| Omit the end and request a first tick at `start = latest_end`, then try `start = forever` | Both give no cycles | `RunConfig::bounds` uses exclusive `FOREVER` for an omitted end, allowing the first tick. A start at `forever` fails with `run.bounds` (CRUN-2, CRUN-3). The separate test host uses exclusive `latest_end` (#3205). |
| Ask for 0s in `start`. Read `is_scheduled_now` there and in `stop` after a failed evaluation or a run with no cycles | True in these hooks | False outside delivery to the body (CAP-4). In a run with no cycles the wake remains pending. |
| Request a valid wall-clock duration in real time. Separately, make the logger panic on the final count of dropped wakes | Two clock reads. The drop logger swallows the exception. | One UTC read, zero for a rejected delay (CAP-4, TIME-8). A logger panic after a successful stop gives `engine.panic` (CRUN-6). See [given.rs](../graph/given.rs). |
| Run at 149us with the clock at 149us and exclusive end 150us, then ask for the next cycle | Waits for the end unless stopped or woken | Returns `Next::End` immediately. See [drivers.rs](../graph/drivers.rs), `a_wake_at_the_end_does_not_run` (CRUN-2, CRUN-3). |
