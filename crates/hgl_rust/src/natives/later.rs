//! Core natives beyond the four value families. Those of a slice have a body here. Most
//! others have none in the table: they wait for engine or emitter work, or are written
//! elsewhere (`nodes`).

use super::Native;

/// The declarations with Rust bodies.
#[rustfmt::skip]
pub(super) const WRITTEN: &[Native] = &[
    // IDX-10: a step of 0 fails. The emitter gives the length of the list as `values`.
    Native::new("slice_str", &["str", "i64", "ClosedEnds", "i64?", "i64?"], "str",
        "hgl_value_rules::slices::slice_str(&text, step, closed, begin, end)").raises(),
    Native::new("slice_bytes", &["bytes", "i64", "ClosedEnds", "i64?", "i64?"], "bytes",
        "hgl_value_rules::slices::slice_bytes(&data, step, closed, begin, end)").raises(),
    Native::new("slice_walk", &["list<T>", "i64", "ClosedEnds", "i64?", "i64?"], "tuple<i64, i64>",
        "hgl_value_rules::slices::slice_walk(values, step, closed, begin, end)").raises(),
];

#[cfg(test)]
const CAPABILITIES: &str = "Written in value code (`nodes::capabilities`)";
#[cfg(test)]
const POOLS: &str = "The buffer pool of a run (7a)";
#[cfg(test)]
const LENGTH: &str = "Written in value code and lifted over a window (`graphs::lifted`)";
#[cfg(test)]
const CHANGES: &str = "Written in value code for a local (`nodes::changes`)";
#[cfg(test)]
const KEYS: &str = "Written in value code (`nodes::changes`)";
#[cfg(test)]
const KEY_SET: &str = "A node of the engine, wired where it is called (`graphs`)";
#[cfg(test)]
const DIFFERENCE: &str = "The difference of two sets, which hgl-rust does not write yet (SET-3)";
#[cfg(test)]
const HELD: &str = "Written in value code (`nodes::keyed`) and lifted (`graphs::lifted`)";
#[cfg(test)]
const ENDPOINTS: &str = "Endpoint and delta emission (3c)";
#[cfg(test)]
const ACTIVITY: &str = "Written in value code (`nodes::capabilities`)";
#[cfg(test)]
const FORMAT: &str = "Written from the plan of each call (`nodes::format`)";
#[cfg(test)]
const LIVE_FORMAT: &str =
    "Written from the plan of each call, which reads its inputs (`nodes::format`)";
#[cfg(test)]
const MAP: &str = "Dynamic child graphs (4b)";
#[cfg(test)]
const REDUCE: &str = "Tree and ordered reduction (4c)";
#[cfg(test)]
const OUTPUT: &str = "Written where it is called (`nodes::texts`), and lifted (`graphs::texts`)";
#[cfg(test)]
const ZONES: &str = "Time zone data (V3b)";
#[cfg(test)]
const EQUALITY: &str = "Written in value code (`nodes::ordinary`). A lifted call waits";
#[cfg(test)]
const STRUCTURAL: &str = "The order of abstract structs (3a, 3c)";
#[cfg(test)]
const TYPES: &str = "Type representation (3c)";
#[cfg(test)]
const NUMBER: &str = "Written in value code (`nodes::enums`) and lifted (`graphs::lifted`)";
#[cfg(test)]
const MEMBER_TEXT: &str =
    "Written by the name of the member (`nodes::texts`) and lifted (`graphs::lifted`)";
#[cfg(test)]
const LOOKUP: &str = "Written in value code (`nodes::keyed`). A lifted call waits";
#[cfg(test)]
const SERVICES: &str = "Service IDs (6b)";

/// The declarations whose Rust depends on the types of a call: written, with no row above.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const ELSEWHERE: &[super::Elsewhere] = &[
    ("native impl const fn get<K, T>(store: dict<K, T>, key: K) -> result<T, error>", LOOKUP),
    ("native const fn _dict_get<K, T>(store: dict<K, T>, key: K) -> result<T, error>", LOOKUP),
    (r#"native impl const fn convert<E>(value: E) -> str
    requires E in enum"#, MEMBER_TEXT),
    (r#"native impl const fn convert<E>(value: E) -> i64
    requires E in enum"#, NUMBER),
    (r#"native impl const fn convert<E, const invalid: InvalidPolicy = .error>(value: i64) -> result<E, error>
    requires E in enum && invalid == .error"#, NUMBER),
    (r#"native impl const fn convert<E, const invalid: InvalidPolicy>(value: i64) -> E
    requires E in enum && invalid == .fail"#, NUMBER),
];

/// Bindings ahead of the pinned core with no Rust body in the table (NATIVE-1,
/// hgl_core#282, hgl_core#950, hgl_core#1046). Those with one are in `temporal::AHEAD`.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const AHEAD: &[super::Deferred] = &[
    ("native impl const fn difference<T>(a: set<T>, b: set<T>) -> set<T>", DIFFERENCE),
    ("native impl fn difference<T>(a: set<T>, b: set<T>) -> set<T>", DIFFERENCE),
    ("native const fn _set_has<T>(store: set<T>, key: T) -> bool", HELD),
    ("native const fn zoned_at(instant: datetime, zone: timezone) -> zoned_datetime", ZONES),
    ("native const fn zoned_from_local(local: civil_datetime, zone: timezone) -> zoned_datetime", ZONES),
    ("native const fn zoned_instant(value: zoned_datetime) -> datetime", ZONES),
    ("native const fn zoned_zone(value: zoned_datetime) -> timezone", ZONES),
    ("native const fn timezone_name(zone: timezone) -> str", ZONES),
    ("native const fn timezone_named(name: str) -> result<timezone, error>", ZONES),
];

/// The declarations with no Rust body in the table.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const DEFERRED: &[super::Deferred] = &[
    (r#"export native const fn make_buffer_pool{
    buffer_size: i64 = 8_192,
    low_water_mark: i64 = 2_097_152,
    high_water_mark: i64 = 4_194_304
}() -> BufferPool"#, POOLS),
    ("native const fn log(logger: Logger, level: LogLevel, message: str)", CAPABILITIES),
    (r#"native impl const fn schedule(
    capability: Scheduler,
    at: duration,
    tag: str? = null,
    on_wall_clock: bool = false,
)"#, CAPABILITIES),
    (r#"native impl const fn schedule(
    capability: Scheduler,
    at: datetime,
    tag: str? = null,
    on_wall_clock: bool = false,
)"#, CAPABILITIES),
    ("export native const fn un_schedule(scheduler: Scheduler, tag: str? = null)", CAPABILITIES),
    ("export native const fn reset(scheduler: Scheduler)", CAPABILITIES),
    ("native impl const fn schedule(capability: Alarm, at: duration)", CAPABILITIES),
    ("native impl const fn schedule(capability: Alarm, at: datetime)", CAPABILITIES),
    ("native impl const fn get<V>(store: GlobalState, const key: str) -> result<V, error>", CAPABILITIES),
    ("native impl const fn has(store: GlobalState, const key: str) -> bool", CAPABILITIES),
    ("native impl const fn put<V>(store: GlobalState, const key: str, value: V)", CAPABILITIES),
    ("native const fn _store_put<V>(store: GlobalState, const key: str, value: V)", CAPABILITIES),
    ("native impl const fn len<T>(values: list<T>) -> i64", LENGTH),
    ("native impl const fn len<T>(values: set<T>) -> i64", HELD),
    ("native impl const fn len<K, V>(values: dict<K, V>) -> i64", HELD),
    ("native impl const fn has<K, V>(store: dict<K, V>, key: K) -> bool", HELD),
    ("native impl const fn has<T>(store: set<T>, key: T) -> bool", HELD),
    ("native impl const fn remove<K, V>(var values: dict<K, V>, key: K)", CHANGES),
    ("native impl const fn remove<T>(var values: set<T>, key: T)", CHANGES),
    ("export native const fn valid<T>(input: endpoint<T>) -> bool", ENDPOINTS),
    ("export native const fn all_valid<T>(input: endpoint<T>) -> bool", ENDPOINTS),
    ("export native const fn modified<T>(input: endpoint<T>) -> bool", ENDPOINTS),
    ("export native const fn delta_value<T>(input: endpoint<T>) -> delta<T>", ENDPOINTS),
    ("export native const fn removed_value<V, Max, Min>(input: endpoint<rolling_window<V, Max, Min>>) -> V", "Written for input windows (`nodes::values`)"),
    ("export native const fn last_modified<T>(input: endpoint<T>) -> datetime?", ENDPOINTS),
    ("export native const fn invalidate<T>(input: endpoint<T>)", ENDPOINTS),
    ("export native const fn is_active<T>(input: endpoint<T>) -> bool", ACTIVITY),
    ("export native const fn activate<T>(input: endpoint<T>)", ACTIVITY),
    ("export native const fn passivate<T>(input: endpoint<T>)", ACTIVITY),
    (r#"native impl const fn format<...As, ...Ks>{
    const not_valid: str = "<not valid>",
    const ticked: str = "*",
}(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str"#, FORMAT),
    (r#"native const fn _format_value<...As, ...Ks>{
    const not_valid: str = "<not valid>",
    const ticked: str = "*",
}(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str"#, FORMAT),
    (r#"native const fn _format<...As, ...Ks>{
    const not_valid: str = "<not valid>",
    const ticked: str = "*",
}(const fmt_str: str, engine_time: Clock, args: ...endpoint<As>, kwargs: ...{endpoint<Ks>}) -> str"#, LIVE_FORMAT),
    ("native impl const fn keys<K, V>(dictionary: dict<K, V>) -> set<K>", KEYS),
    ("native impl fn keys<K, V>(dictionary: dict<K, V>) -> set<K>", KEY_SET),
    ("native const fn _dict_keys<K, V>(dictionary: dict<K, V>) -> set<K>", KEYS),
    ("export native const fn append<V>(var values: list<V>, item: V)", CHANGES),
    ("export native const fn extend<V>(var values: list<V>, items: list<V>)", CHANGES),
    (r#"native impl fn map<K, R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> dict<K, R>
    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> dict<K, R>
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> dict<K, R>
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, set<K>} }
          && any arg in arg_keys(As) { As[arg] == set<K> && Ps[arg] in {K, atomic<K>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>, set<K>} }
          && each arg in arg_keys(As) { !(As[arg] == set<K>) || Ps[arg] in {set<K>, K, atomic<K>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> dict<K, R>
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>, set<K>} }
          && any arg in arg_keys(As) { As[arg] == set<K> && strip_null(Ps[arg]) in {K, atomic<K>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>, set<K>} }
          && each arg in arg_keys(As) { !(As[arg] == set<K>) || strip_null(Ps[arg]) in {set<K>, K, atomic<K>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>}
                                         || As[arg] == set<K> && Ps[arg] in {K, atomic<K>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> list<R>
    requires any arg in arg_keys(As) { As[arg] == list<Ps[arg]> }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], list<Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == i64)"#, MAP),
    (r#"native impl fn map<R, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
}(f: fn(...{Ps}) -> R, args: ...{As for f without key}) -> list<R>
    requires any arg in arg_keys(As) { As[arg] in {list<Ps[arg]>, list<strip_null(Ps[arg])>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   list<Ps[arg]>, list<strip_null(Ps[arg])>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], list<Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == i64)"#, MAP),
    (r#"native impl fn map<K, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, set<K>} }
          && any arg in arg_keys(As) { As[arg] == set<K> && Ps[arg] in {K, atomic<K>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>, set<K>} }
          && each arg in arg_keys(As) { !(As[arg] == set<K>) || Ps[arg] in {set<K>, K, atomic<K>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<K, ...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
    keys: set<K>? = null,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>, set<K>} }
          && any arg in arg_keys(As) { As[arg] == set<K> && strip_null(Ps[arg]) in {K, atomic<K>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>, set<K>} }
          && each arg in arg_keys(As) { !(As[arg] == set<K>) || strip_null(Ps[arg]) in {set<K>, K, atomic<K>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>}
                                         || As[arg] == set<K> && Ps[arg] in {K, atomic<K>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == K)"#, MAP),
    (r#"native impl fn map<...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] == list<Ps[arg]> }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], list<Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == i64)"#, MAP),
    (r#"native impl fn map<...Ps, ...As, const key: str = "key">{
    const join: Join = .inner,
}(f: fn(...{Ps}), args: ...{As for f without key})
    requires any arg in arg_keys(As) { As[arg] in {list<Ps[arg]>, list<strip_null(Ps[arg])>} }
          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),
                                                   list<Ps[arg]>, list<strip_null(Ps[arg])>} }
          && !each arg in arg_keys(As) { As[arg] in {Ps[arg], list<Ps[arg]>} }
          && (!(key in arg_keys(Ps)) || Ps[key] == i64)"#, MAP),
    (r#"native impl fn reduce<V, const associative: bool = associative(f)>(
    f: fn(V, V) -> V, items: list<V>, zero: V? = null) -> V
    requires associative"#, REDUCE),
    (r#"native impl fn reduce<V,
    const associative: bool = associative(f),
    const commutative: bool = commutative(f),
>(f: fn(V, V) -> V, items: set<V>, zero: V? = null) -> V
    requires associative && commutative"#, REDUCE),
    (r#"native impl fn reduce<K, V,
    const associative: bool = associative(f),
    const commutative: bool = commutative(f),
>(f: fn(V, V) -> V, items: dict<K, V>, zero: V? = null) -> V
    requires associative && commutative"#, REDUCE),
    (r#"native impl fn reduce<L, R, const associative: bool = associative(f)>(
    f: fn(L, R) -> L, items: list<R>, zero: L) -> L
    requires !associative"#, REDUCE),
    ("export native const fn write(text: str, stream: Stream = .out, flush: bool = false)", OUTPUT),
    ("native impl const fn add_(lhs: zoned_datetime, rhs: duration) -> zoned_datetime", ZONES),
    ("native impl const fn sub_(lhs: zoned_datetime, rhs: duration) -> zoned_datetime", ZONES),
    (r#"native impl const fn eq_<T>(lhs: T, rhs: T) -> bool
    requires !compare_(T, T)"#, EQUALITY),
    ("native impl const fn eq_(lhs: zoned_datetime, rhs: zoned_datetime, utc: bool = false) -> bool", ZONES),
    (r#"native impl const fn compare_<S>(lhs: S, rhs: S) -> CmpResult
    requires S in abstract struct"#, STRUCTURAL),
    ("native impl const fn convert(value: Type) -> str", TYPES),
    ("native impl const fn convert(value: requestor_id) -> str", SERVICES),
    ("native impl const fn convert(value: request_id) -> str", SERVICES),
];
