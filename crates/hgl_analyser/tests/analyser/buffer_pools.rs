//! The buffer pool (TIME-13): `inject buffer_pool`, a constant and an
//! adaptor's option of the type `BufferPool`, and what rejects.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common::marked;

/// TIME-13's illustration: a pool given to two native adaptors, and read in
/// a hook beside the run's own.
#[test]
fn a_pool_is_a_constant_an_option_and_an_injected_capability() {
    let pools = r#"module examples.pools

export feed pieces() -> bytes
channel wire() -> bytes

export adaptor reader serves pieces { pieces = wire() }
export native adaptor link{host: str, pool: BufferPool? = null} serves wire

export const FEEDS: BufferPool =
    make_buffer_pool{buffer_size: 65_536, high_water_mark: 67_108_864}()
const OTHER: BufferPool = FEEDS

const fn above(pool: BufferPool, limit: i64) -> bool =>
    pool.used_bytes > limit

/** Whether much of either pool is in use, asked at each piece. */
fn busy(piece: bytes) -> bool {
    inject buffer_pool
    when {
        let feeds = FEEDS
        let kept = feeds.kept_bytes + OTHER.kept_bytes + buffer_pool.kept_bytes
        return above(FEEDS, 60_000_000) || above(buffer_pool, 4_000_000) || kept < 0
    }
}

export fn watch() {
    debug_print("a {}", busy(pieces{path: "a"}()))
    debug_print("b {}", busy(pieces{path: "b"}()))
}
"#;
    let live = r#"application examples.pools.live

use examples.pools::{FEEDS, link, reader, watch}

bind reader at "a"
bind reader at "b"
bind link{host: "a.example", pool: FEEDS} at "a"
bind link{host: "b.example", pool: FEEDS} at "b"

run watch()
"#;
    marked(&[("pools.hgl", pools), ("live.hgl", live)]);
}

/// TIME-13's rejections.
#[test]
fn any_other_use_of_a_pool_rejects() {
    marked(&[(
        "m.hgl",
        r#"module m
feed pieces() -> bytes
channel wire() -> bytes
const FEEDS: BufferPool = make_buffer_pool()
const USED: i64 = FEEDS.used_bytes #! injectable/capability.as_value TIME-13
const fn used() -> i64 => FEEDS.used_bytes #! injectable/capability.as_value TIME-13
adaptor direct{pool: BufferPool} serves pieces {
    let n = pool.used_bytes #! injectable/capability.as_value TIME-13
    pieces = wire()
}
fn made(x: i64) -> i64 {
    when {
        let pool = make_buffer_pool() #! injectable/capability.as_value TIME-13
        return pool.used_bytes
    }
}
fn kept_(x: i64) -> i64 {
    state kept: BufferPool = FEEDS #! injectable/capability.as_value TIME-13; injectable/capability.as_value TIME-13
    when { return x }
}
fn sized(const pool: BufferPool) -> i64 { #! injectable/capability.as_value TIME-13
    when { return 1 }
}
fn same(x: i64) -> bool {
    when { return FEEDS == FEEDS } #! injectable/capability.as_value TIME-13; injectable/capability.as_value TIME-13
}
"#,
    )]);
}

/// TIME-13, condition 2: what a place of the type is given, and where the
/// type and the call stand.
#[test]
fn a_pool_is_given_by_a_call_a_name_or_null() {
    marked(&[
        (
            "m.hgl",
            r#"module m
export channel wire() -> bytes
export const FEEDS: BufferPool = make_buffer_pool()
export const NAMED: BufferPool = (FEEDS)
const CHOSEN: BufferPool = if true { FEEDS } else { NAMED } #! injectable/capability.as_value TIME-13
const EITHER: BufferPool? = null #! injectable/capability.as_value TIME-13
const MANY: list<BufferPool> = [FEEDS] #! injectable/capability.as_value TIME-13; injectable/capability.as_value TIME-13
const SIZED: BufferPool = make_buffer_pool{buffer_size: FEEDS.used_bytes}() #! injectable/capability.as_value TIME-13
const KEPT: i64 = make_buffer_pool().kept_bytes #! injectable/capability.as_value TIME-13
export native adaptor link{pool: BufferPool} serves wire
export native adaptor own{pool: BufferPool = make_buffer_pool{buffer_size: 4096}()} serves wire
export native adaptor named{pool: BufferPool? = FEEDS} serves wire
export native adaptor chosen{pool: BufferPool = if true { FEEDS } else { NAMED }} serves wire #! injectable/capability.as_value TIME-13
export native adaptor many{pools: list<BufferPool>, n: i64 = FEEDS.used_bytes} serves wire #! injectable/capability.as_value TIME-13; injectable/capability.as_value TIME-13
feed other(pool: BufferPool) -> bytes #! injectable/capability.as_value TIME-13; local:type/interface.form SVC-2
struct Held { pool: BufferPool } #! injectable/capability.as_value TIME-13
const fn given() -> BufferPool => FEEDS #! injectable/capability.as_value TIME-13; injectable/capability.as_value TIME-13
const fn maybe(pool: BufferPool?) -> i64 => 1 #! injectable/capability.as_value TIME-13
const fn fallen(pool: BufferPool = FEEDS) -> i64 => pool.used_bytes #! injectable/capability.as_value TIME-13
export fn go(const n: i64 = 1) { debug_print("{}", n) }

test pools_of_a_test {
    bind link{pool: FEEDS} at "a"
    bind link{pool: make_buffer_pool()} at "b"
    bind named{pool: null} at "c"
    bind own at "d"
    bind link{pool: if true { FEEDS } else { NAMED }} at "e" #! injectable/capability.as_value TIME-13
    let n = FEEDS.used_bytes #! injectable/capability.as_value TIME-13
    let kept = FEEDS #! injectable/capability.as_value TIME-13
    assert true
}
"#,
        ),
        (
            "app.hgl",
            r#"application app
use m::{FEEDS, go, link, named}
bind link{pool: make_buffer_pool{buffer_size: 1_024}()} at "a"
bind named{pool: null}
inject global_state
put(global_state, "n", FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
run go(FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
"#,
        ),
    ]);
}

/// TIME-13, condition 4: a node uses a pool in its hooks, for a property, for
/// a `let` and for a parameter of its type; a value function uses one it is
/// given.
#[test]
fn a_pool_is_used_in_the_hooks_of_a_node() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const fn used(pool: BufferPool) -> i64 {
    let held = pool
    return held.used_bytes + held.kept_bytes
}
const fn boxed<T>(value: T) -> list<T> => [value]
const fn run_it(f: const fn(i64) -> i64) -> i64 => f(1)
fn node(x: i64) -> i64 {
    inject buffer_pool, logger
    cache at_start: i64 = 0
    start { at_start = used(FEEDS) + buffer_pool.used_bytes }
    when x > FEEDS.used_bytes {
        let either = if x > 1 { FEEDS } else { buffer_pool }
        return used(either) + used(FEEDS)
    }
    stop { log_info(logger, "{used(buffer_pool)}") }
}
fn initial(x: i64) -> i64 {
    state n: i64 = FEEDS.used_bytes #! injectable/capability.as_value TIME-13
    when { return x + n }
}
fn retained(x: i64) -> i64 {
    inject buffer_pool
    when {
        var again = FEEDS #! injectable/capability.as_value TIME-13
        let two = (FEEDS, 1) #! injectable/capability.as_value TIME-13
        let three = [buffer_pool] #! injectable/capability.as_value TIME-8
        let four = boxed(FEEDS) #! injectable/capability.as_value TIME-13
        FEEDS #! injectable/capability.as_value TIME-13; warning/statement.no_effect ERR-10
        return run_it(fn(n) => FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
    }
}
fn assigned(x: i64) -> i64 {
    inject buffer_pool
    when {
        buffer_pool.used_bytes = 1 #! name/binding.immutable NATIVE-6
        FEEDS.used_bytes = 1 #! name/binding.immutable EXPR-3
        return x
    }
}
fn captured(x: i64) -> i64 {
    inject buffer_pool
    when { return run_it(fn(n) => buffer_pool.used_bytes) } #! name/name.captured FN-14
}
fn graph(x: i64) -> i64 => x + FEEDS.used_bytes #! injectable/capability.as_value TIME-13
fn source() -> i64 {
    inject buffer_pool #! phase/source.statement SOURCE-1
    cache n: i64 = 0
    start { n = FEEDS.used_bytes } #! injectable/capability.as_value TIME-13
    { yield 1us: n + buffer_pool.used_bytes } #! injectable/capability.as_value TIME-13
}
fn unread() -> i64 {
    inject clock, buffer_pool #! phase/source.statement SOURCE-1
    { yield 1us: 1 }
}
"#,
    )]);
}

/// Core's CAP-9, item 5: a pool that no run could make is a constant that
/// fails (UNIT-13, UNIT-8, ERR-9).
#[test]
fn a_pool_with_settings_that_none_has_fails_as_a_constant_does() {
    marked(&[(
        "m.hgl",
        r#"module m
channel wire() -> bytes
const SIZE: i64 = 1_024
# CTRL-11: a local may be assigned after its declaration.
const fn zero() -> i64 {
    var n: i64
    n = 0
    return n
}
const fn from_null() -> i64 {
    var n: i64?
    return if n == null { 0 } else { 1 }
}
const fn size(n: i64) -> i64 => n
const UNUSED: BufferPool = make_buffer_pool{buffer_size: zero()}() #! type/constant.failure UNIT-13
const NULL_SIZE: BufferPool = make_buffer_pool{buffer_size: from_null()}() #! type/constant.failure UNIT-13
const VALID: BufferPool = make_buffer_pool{buffer_size: size(1)}()
const SMALL: BufferPool = make_buffer_pool{buffer_size: 0}() #! type/constant.failure UNIT-13
const LOW: BufferPool = make_buffer_pool{low_water_mark: -1}() #! type/constant.failure UNIT-13
const HIGH: BufferPool = make_buffer_pool{high_water_mark: -SIZE}() #! type/constant.failure UNIT-13
const CROSSED: BufferPool = make_buffer_pool{low_water_mark: SIZE, high_water_mark: SIZE - 1}() #! type/constant.failure UNIT-13
const UNDER_THE_DEFAULT: BufferPool = make_buffer_pool{high_water_mark: SIZE}() #! type/constant.failure UNIT-13
const NONE_KEPT: BufferPool = make_buffer_pool{low_water_mark: 0, high_water_mark: 0}()
const LEVEL: BufferPool = make_buffer_pool{low_water_mark: SIZE * 4, high_water_mark: SIZE * 4}()
native adaptor computed{pool: BufferPool = make_buffer_pool{buffer_size: zero()}()} serves wire #! type/constant.failure UNIT-8
native adaptor link{pool: BufferPool = make_buffer_pool{buffer_size: -1}()} serves wire #! type/constant.failure UNIT-8
native adaptor plain{pool: BufferPool} serves wire
test a_bind {
    bind plain{pool: make_buffer_pool{low_water_mark: size(2), high_water_mark: 1}()} #! type/constant.failure ERR-9
    assert true
}
test a_literal_bind {
    bind plain{pool: make_buffer_pool{buffer_size: 0}()} #! type/constant.failure ERR-9
    assert true
}
"#,
    )]);
}

/// A core of before the pool: a capability that has no type would be of
/// any, so `inject` does not name it there.
#[test]
fn a_core_with_no_pool_has_no_such_capability() {
    let core = hgl_analyser::CORE_FILES
        .map(|(name, text)| (name, text.replace("BufferPool", "PoolOfBuffers")));
    let core = core.iter().map(|(name, text)| (*name, text.as_str()));
    let source = r#"module m
fn held(beat: i64) -> str {
    inject buffer_pool #! injectable/inject.unknown_capability TIME-8
    when { return buffer_pool.used_bytes }
}
"#;
    marked(
        &[("m.hgl", source)]
            .into_iter()
            .chain(core)
            .collect::<Vec<_>>(),
    );
}

/// TIME-13, condition 2: a place of another type holds no pool, `any` and
/// `any?` among them, whether a constant, an option or a `let`.
#[test]
fn a_place_of_any_type_takes_no_pool() {
    marked(&[(
        "m.hgl",
        r#"module m
channel wire() -> bytes
feed pieces() -> bytes
const FEEDS: BufferPool = make_buffer_pool()
const MADE: any = make_buffer_pool() #! injectable/capability.as_value TIME-13
const NAMED: any = FEEDS #! injectable/capability.as_value TIME-13
const MAYBE: any? = FEEDS #! injectable/capability.as_value TIME-13
native adaptor link{made: any = make_buffer_pool()} serves wire #! injectable/capability.as_value TIME-13
native adaptor named{pool: any? = FEEDS} serves wire #! injectable/capability.as_value TIME-13
adaptor reader{pool: any = FEEDS} serves pieces { pieces = wire() } #! injectable/capability.as_value TIME-13
native adaptor whole{one: BufferPool? = FEEDS, two: BufferPool = make_buffer_pool()} serves wire
fn leaked(x: i64) -> any {
    when {
        let held: any = FEEDS #! injectable/capability.as_value TIME-13
        return held
    }
}
fn kept_(x: i64) -> i64 {
    state store: any = 0
    when {
        let held: any? = FEEDS #! injectable/capability.as_value TIME-13
        let either = if x > 1 { FEEDS } else { null } #! injectable/capability.as_value TIME-13
        return x
    }
}
test a_bind {
    bind named{pool: FEEDS} #! injectable/capability.as_value TIME-13
    assert true
}
"#,
    )]);
}

/// FN-17, TIME-13: `make_buffer_pool` given as a function would be called by
/// what takes it, for no constant and no option.
#[test]
fn make_buffer_pool_is_given_to_no_function() {
    marked(&[(
        "m.hgl",
        r#"module m
const fn used_by<T>(make: const fn() -> T, read: const fn(T) -> i64) -> i64 => read(make())
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
const fn listed<T>(make: const fn() -> T) -> list<T> => [make()]
const USED: i64 = used_by(make_buffer_pool, used) #! injectable/capability.as_value TIME-13
fn node(x: i64) -> i64 {
    when {
        let made = listed(make_buffer_pool) #! injectable/capability.as_value TIME-13
        return used_by(make_buffer_pool, used) #! injectable/capability.as_value TIME-13
    }
}
"#,
    )]);
}

/// SVC-10, TIME-13: the body of an adaptor of HGL reads its option for
/// nothing, one of the type `BufferPool?` neither, whatever it asks of it.
#[test]
fn an_adaptors_body_reads_no_optional_pool() {
    marked(&[(
        "m.hgl",
        r#"module m
feed pieces() -> bytes
channel wire() -> bytes
adaptor direct{pool: BufferPool? = null} serves pieces {
    let copy = pool #! injectable/capability.as_value TIME-13
    let many = [pool] #! injectable/capability.as_value TIME-13
    let pair = (pool, 1) #! injectable/capability.as_value TIME-13
    if pool == null { } #! injectable/capability.as_value TIME-13
    pieces = wire()
}
adaptor quiet{pool: BufferPool? = null} serves pieces { pieces = wire() }
const FEEDS: BufferPool = make_buffer_pool()
test binds {
    bind quiet{pool: null} at "a"
    bind quiet{pool: FEEDS} at "b"
    assert true
}
"#,
    )]);
}

/// TYPE-18, TIME-13: the operand of a `type(...)` is held to what is around
/// it, though nothing evaluates it.
#[test]
fn a_type_query_uses_a_pool_as_what_is_around_it_does() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const MADE: Type = type(make_buffer_pool()) #! injectable/capability.as_value TIME-13
const READ: Type = type(FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
const fn named() -> Type => type(FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
const fn given(pool: BufferPool) -> Type => type(pool.used_bytes)
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
const fn boxed<T>(value: T) -> list<T> => [value]
const fn run_it(f: const fn(i64) -> Type) -> Type => f(1)
fn node(x: i64) -> i64 {
    inject buffer_pool
    when {
        let one = type(FEEDS.used_bytes)
        let two = type(used(FEEDS) + buffer_pool.used_bytes)
        let three = type(type(FEEDS.used_bytes))
        let four = type({
            let held = FEEDS
            held.used_bytes
        })
        let listed = type([FEEDS]) #! injectable/capability.as_value TIME-13
        let made = type(make_buffer_pool()) #! injectable/capability.as_value TIME-13
        let whole = type(FEEDS) #! injectable/capability.as_value TIME-13
        let held = type(boxed(FEEDS)) #! injectable/capability.as_value TIME-13
        let within = run_it(fn(n) => type(FEEDS.used_bytes)) #! injectable/capability.as_value TIME-13
        return x
    }
}
fn graph(x: i64) -> i64 {
    let one = type(FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
    return x
}
fn source() -> i64 {
    cache one: Type = type(FEEDS.used_bytes) #! injectable/capability.as_value TIME-13
    { yield 1us: 1 }
}
"#,
    )]);
}

/// TYPE-10, TYPE-11, GEN-3: a size in a type and a `requires` are settled as
/// the program is checked, when no run has a pool, also in a hook. A call
/// written in the size is a fault of its own (UNIT-13).
#[test]
fn a_size_and_a_requirement_read_no_pool() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const SIZE: i64 = 3
struct Fixed { xs: list<i64, SIZE> }
struct Bad {
    xs: list<i64, FEEDS.used_bytes> #! injectable/capability.as_value TIME-13
    inner: tuple<i64, list<list<i64, (1 + FEEDS.kept_bytes)>, 3>> #! injectable/capability.as_value TIME-13
}
const fn through(n: i64) -> i64 => n
fn sized(xs: list<i64, FEEDS.used_bytes>) -> i64 { when { return 1 } } #! injectable/capability.as_value TIME-13
fn called(xs: list<i64, through(FEEDS.used_bytes)>) -> i64 { when { return 1 } } #! injectable/capability.as_value TIME-13; type/list.size TYPE-10
fn made(xs: list<i64, make_buffer_pool().used_bytes>) -> i64 { when { return 1 } } #! injectable/capability.as_value TIME-13; type/list.size TYPE-10
fn windowed(xs: rolling_window<i64, FEEDS.used_bytes>) -> i64 { when { return 1 } } #! injectable/capability.as_value TIME-13
fn node(x: i64) -> i64 {
    inject buffer_pool
    when {
        let held = FEEDS
        var one: list<i64, FEEDS.used_bytes> = [] #! injectable/capability.as_value TIME-13; type/type.mismatch EXPR-5
        var two: list<i64, held.used_bytes> = [] #! injectable/capability.as_value TIME-13; type/type.mismatch EXPR-5
        var three: list<i64, buffer_pool.used_bytes> = [] #! injectable/capability.as_value TIME-13; type/type.mismatch EXPR-5
        return x
    }
}
const fn same<T>(x: T) -> T requires type(FEEDS.used_bytes) == T => x #! injectable/capability.as_value TIME-13
"#,
    )]);
}

/// GEN-7: a branch that only an instance reads is held to the same, and is
/// reported once for all of them.
#[test]
fn a_branch_left_to_the_instances_is_asked_too() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
const fn named<T>(x: T) -> i64 => if T is i64 { FEEDS.used_bytes } else { 2 } #! injectable/capability.as_value TIME-13
const ONE: i64 = named(1)
const TWO: i64 = named("a")
const fn given<T>(x: T, pool: BufferPool) -> i64 => if T is i64 { used(pool) } else { pool.kept_bytes }
fn node<T>(x: T) -> i64 {
    when {
        if T is i64 {
            let held: any = FEEDS #! injectable/capability.as_value TIME-13
            let listed = type([FEEDS]) #! injectable/capability.as_value TIME-13
            return given(1, FEEDS) + given("a", FEEDS)
        }
        return 2
    }
}
fn both(x: i64, y: str) -> i64 => node(x) + node(y)
"#,
    )]);
}

/// GEN-7, CTRL-16, TYPE-18: each instance reads its own branch of a
/// `type(...)`, and one that uses a pool so is reported whatever another
/// instance reads there, before it or after.
#[test]
fn each_instances_reading_of_a_type_query_is_asked() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
const fn first<T>(x: T) -> Type => type(if T is i64 { FEEDS.used_bytes } else { 1 }) #! injectable/capability.as_value TIME-13
const FIRST_POOL: Type = first(1)
const FIRST_NONE: Type = first("a")
const fn last<T>(x: T) -> Type => type(if T is i64 { FEEDS.used_bytes } else { 1 }) #! injectable/capability.as_value TIME-13
const LAST_NONE: Type = last("a")
const LAST_POOL: Type = last(1)
fn node<T>(x: T) -> i64 {
    inject buffer_pool
    when {
        let constant = type(if T is i64 { [FEEDS] } else { 1 }) #! injectable/capability.as_value TIME-13
        let injected = type(if T is i64 { [buffer_pool] } else { 1 })
        let admitted = type(if T is i64 { used(FEEDS) } else { buffer_pool.used_bytes })
        return 0
    }
}
fn both(a: i64, b: str) -> i64 => node(a) + node(b) #! injectable/capability.as_value TIME-8
fn other<T>(x: T) -> i64 {
    when {
        let constant = type(if T is i64 { [FEEDS] } else { 1 }) #! injectable/capability.as_value TIME-13
        return 0
    }
}
fn turned(a: i64, b: str) -> i64 => other(b) + other(a)
"#,
    )]);
}

/// ERR-9: a `type(...)` in what a call gives a pool for a type is not
/// reported beside the call.
#[test]
fn a_type_query_of_a_given_pool_is_reported_at_the_call() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
const fn boxed<T>(v: T) -> Type => type([v])
const fn plain(n: i64) -> Type => boxed(n)
fn node(x: i64) -> i64 {
    when {
        let held = boxed(FEEDS) #! injectable/capability.as_value TIME-8
        return x
    }
}
"#,
    )]);
}

/// GEN-5, FN-17: a reading that only tries a candidate, or that waits for an
/// instance to choose one, reports nothing of an admitted use.
#[test]
fn a_type_query_read_for_a_choice_reports_no_admitted_use() {
    marked(&[(
        "m.hgl",
        r#"module m
const FEEDS: BufferPool = make_buffer_pool()
operator read<T>(x: T, n: i64) -> i64
impl const fn read(x: i64, n: i64) -> i64 => n
impl const fn read(x: str, n: i64) -> i64 => n + 1
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
const fn beside<T>(x: T, pool: BufferPool) -> T => x
const fn run_any<T>(x: T, f: const fn(T) -> Type) -> Type => f(x)
const fn run_two<T>(f: const fn(T) -> Type, x: T) -> Type => f(x)
fn node<T>(x: T) -> i64 requires read(T, i64) -> i64 {
    inject buffer_pool
    when {
        let one = type(read(x, used(FEEDS)))
        let two = type(read(beside(x, buffer_pool), FEEDS.used_bytes))
        let three = type({
            let held = FEEDS
            let next = beside(read(x, held.used_bytes), held)
            read(next, used(held))
        })
        return 0
    }
}
fn both(a: i64, b: str) -> i64 => node(a) + node(b)
fn within(x: i64) -> i64 {
    when {
        let one = run_any(x, fn(n) => type(read(n, 1)))
        let two = run_two(fn(n) => type(read(n, 1)), "a")
        let three = type(run_any(x, fn(n) => type(n)) == type(beside(x, FEEDS)))
        return 0
    }
}
"#,
    )]);
}
