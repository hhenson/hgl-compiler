//! Analyser checks for nullable channel parameters whose atomic payload
//! depends on a type argument (SVC-41, TYPE-9, TYPE-12, TYPE-14).

#[path = "analyser/common/mod.rs"]
mod common;

/// SVC-41, TYPE-9, TYPE-14: only the composite instance retains the atomic
/// wrapper, so only its `serves` sees an omittable parameter.
#[test]
fn nullable_atomic_is_checked_after_substitution() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pair { value: i64 }
channel maybe<T>(send: atomic<T>?)
adaptor scalar serves maybe<i64> { }
adaptor composite serves maybe<Pair> { } #! local:type/channel.type SVC-41
"#,
    )]);
}

/// SVC-41, TYPE-9, TYPE-12: normalization also applies inside a container.
/// A list payload stays composite for every T and rejects at declaration.
#[test]
fn the_payload_decides_whether_an_atomic_can_normalize() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pair { value: i64 }
channel items<T>(send: list<atomic<T>>?)
adaptor scalar serves items<i64> { }
adaptor composite serves items<Pair> { } #! local:type/channel.type SVC-41
channel whole<T>(send: atomic<list<T>>?) #! local:type/channel.type SVC-41
adaptor fixed serves whole<i64> { }
"#,
    )]);
}

/// SVC-41, TYPE-9: calls and bindings also supply the type argument.
#[test]
fn calls_and_bindings_check_the_concrete_payload() {
    common::marked(&[
        (
            "m.hgl",
            r#"module m
export channel maybe<T>(send: atomic<T>?)
export adaptor sink<T> serves maybe<T> { }
feed heard() -> i64
fn quiet<T>(x: i64) -> T { when valid(x) { } }
adaptor scalar serves heard {
    maybe<i64>(1)
    heard = 1
}
adaptor composite serves heard {
    maybe<list<i64>>(quiet<atomic<list<i64>>>(1)) #! local:type/channel.type SVC-41
    heard = 1
}
"#,
        ),
        (
            "live.hgl",
            r#"application live
use m as m
fn strategy() -> i64 => 1
bind m::sink<i64>
bind m::sink<list<i64>> #! local:type/channel.type SVC-41
run strategy()
"#,
        ),
    ]);
}
