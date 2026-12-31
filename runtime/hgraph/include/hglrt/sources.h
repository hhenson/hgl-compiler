// What makes a connection with no input: a constant wired where a connection
// is expected (FN-3), and a source, a body with `yield` (SOURCE-1 to
// SOURCE-4), which core's `replay` is.
//
// A constant is a node of this library. A source is a node the compiler
// writes, whose body is a C++23 coroutine kept in the node's state
// (docs/hgraph-target.md); `resume` takes the step that runs it on to its next
// `yield`, and drives it under the timing SOURCE-2 and SOURCE-3 give.
#pragma once

#include <hglrt/capabilities.h>
#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/given.h>
#include <hglrt/scalar.h>
#include <hglrt/temporal.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/metadata/type_realization.h>

#include <optional>
#include <source_location>
#include <span>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <variant>

namespace hglrt {

// ---- Constants (FN-3) ----------------------------------------------------

namespace detail {

struct constant_error_tag {};
struct unknown_identity_tag {};

template <class T>
struct trait_base<constant_error_tag, T> : std::bool_constant<std::is_same_v<T, error>> {};

template <class T>
struct trait_base<unknown_identity_tag, T> : std::bool_constant<std::is_same_v<T, any> || abstract_value<T>> {};

// TYPE-25: a key with parts holds its value whole, what it does not go by too.
template <class T, class By>
struct trait_children_spec<constant_error_tag, keyed<T, By>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<constant_error_tag, T>::value;
    }
};
template <class T, class By>
struct trait_children_spec<unknown_identity_tag, keyed<T, By>> {
    static constexpr std::span<const trait_node* const> value() {
        return trait_edge_holder<unknown_identity_tag, T>::value;
    }
};

/// Walk the stored types, including fields of recursive structs (ERR-4).
template <class T>
inline constexpr bool constant_holds_error = trait_reach<true>(&trait_node_holder<constant_error_tag, T>::value);

template <class T>
struct native_constant_impl : std::false_type {};

/// True where `T` is a tuple or a fixed list that hgraph holds natively
/// (hgraph#2000) and that is made of leaves, of bundled structs hgraph packs
/// whole (`store_as_bundle`, hgraph#1834), of such tuples and fixed lists and
/// of nullables of those (nullables.h): a constant of it is configured as
/// itself, and hgraph's interning reads the sign of every `f64` in it
/// (NUM-2). An empty one stays opaque, as does one with a nullable of a
/// bundled struct, which is an atomic. Values containing errors use identity
/// comparison to preserve their provenance (ERR-4).
template <class T>
inline constexpr bool native_constant = native_constant_impl<T>::value && !constant_holds_error<T>;

template <class T>
struct native_constant_part
    : std::bool_constant<native_leaf<T> || store_as_bundle<T> || native_constant_impl<T>::value> {};
template <class T>
struct native_constant_part<std::optional<T>> : native_constant_impl<T> {};

template <class First, class... Rest>
struct native_constant_impl<std::tuple<First, Rest...>>
    : std::bool_constant<(native_constant_part<First>::value && ... && native_constant_part<Rest>::value)> {};
template <class T, std::size_t N>
struct native_constant_impl<std::array<T, N>> : std::bool_constant<(N > 0) && native_constant_part<T>::value> {};

} // namespace detail

/// The node of a constant connection of `T` in its temporal `Schema`:
/// it publishes its value once, in the first cycle of its run.
template <class T, class Schema = hgraph::TS<T>>
struct Constant {
    static constexpr auto name = "hgl.const";
    static constexpr bool schedule_on_start = true;

    static constexpr bool atomic = std::is_same_v<Schema, hgraph::TS<T>>;
    // Identity comparison needs to know every held type. A constant that
    // can also hide a value in any or an abstract struct stays unique.
    static constexpr bool identified_storage =
        detail::constant_holds_error<T> &&
        !detail::trait_reach<true>(&detail::trait_node_holder<detail::unknown_identity_tag, T>::value);
    static constexpr bool direct = !identified_storage && (atomic || detail::native_constant<T>);
    using Storage = std::conditional_t<direct, T,
                                       std::conditional_t<identified_storage, identified<T>, configured<T>>>;

    static void eval(hgraph::Scalar<"value", Storage> value, hgraph::Out<Schema> out) {
        if constexpr (direct) {
            hglrt::publish(out, value.value());
        } else {
            hglrt::publish(out, value.value().held);
        }
    }
};

/// FN-3: "An ordinary value of type T is accepted where composition expects
/// a connection of T, and is wired as a constant, one publication when the
/// graph starts." hgraph distinguishes native Float zero signs when it
/// interns nodes, directly and inside native tuples and fixed lists, their
/// bundled parts included (NUM-2, `detail::native_constant`). Constants with
/// errors are interned by identity when every held type is known (ERR-4).
/// Other constants keep separate nodes to preserve the value they publish.
template <class T, class Schema = hgraph::TS<T>>
hgraph::Port<Schema> constant(hgraph::Wiring& wiring, const T& value) {
    using Node = Constant<T, Schema>;
    if constexpr (Node::identified_storage) {
        return hgraph::wire<Node>(wiring, typename Node::Storage{value});
    } else if constexpr ((Node::atomic && std::is_same_v<T, hgraph::Float>) || detail::native_constant<T>) {
        return hgraph::wire<Node>(wiring, value);
    } else {
        using Signature = hgraph::StaticNodeSignature<Node>;
        hgraph::Value scalars{
            hgraph::value_type_for_wiring(Signature::scalar_schema(), wiring.realization_options())};
        {
            auto fields = scalars.as_bundle().begin_mutation();
            if constexpr (Node::direct) {
                fields["value"].set(value);
            } else {
                fields["value"].set(typename Node::Storage{value});
            }
        }
        hgraph::NodeBuilder builder;
        builder.implementation<Node>();
        hgraph::Port<Schema> made{wiring, wiring.add_unique_node(typeid(Node), std::move(builder),
                                                                  std::span<const hgraph::WiringPortRef>{},
                                                                  std::move(scalars))};
        // TIME-9a.1: empty literals and zero-iteration lists have no prior
        // producers. A moving write can supply the only concrete struct.
        if constexpr (detail::holds_abstract<Schema> && (detail::is_list<T>::value || detail::is_dict<T>::value)) {
            if (value.empty()) {
                made.set_parts({}, nullptr);
            }
        }
        return made;
    }
}

// ---- Sources (SOURCE-1 to SOURCE-4) --------------------------------------

/// The time a `yield` gives (SOURCE-2): "A duration is relative to current
/// evaluation time; a datetime is absolute."
using YieldTime = std::variant<duration, datetime>;

/// What a step of a source's body gives: its `yield`'s time and payload,
/// each evaluated once and the time first (SOURCE-2).
template <class T>
struct Yielded {
    YieldTime time;
    T value;
    std::source_location where{}; // ERR-17.3: the yield, before suspension
};

/// A source between two evaluations of its node: the payload it keeps for a
/// target still to come, that target, and the target of its last `yield`,
/// whatever became of it. It is part of the node's state, and starts empty.
template <class T>
struct Source {
    std::optional<T> pending{};
    std::source_location pending_at{};
    datetime target{};
    std::optional<datetime> previous{};
};

/// Resumes the source `source` in its node's evaluation at `now`, and
/// publishes what is due then through `publish`.
///
/// `step()` runs the body on to its next `yield`, giving a `Yielded<T>`, or
/// nothing where the body completes (SOURCE-4: "A bare return or body
/// completion finishes the source"). `scheduler` is the node's scheduler,
/// which `resume` asks for the wake of a target still to come.
///
/// SOURCE-2: "Negative duration fails. Resolve duration addition with
/// checked arithmetic." SOURCE-3: "Targets strictly increase across the
/// invocation, including skipped past targets. The first has no
/// predecessor. A past absolute target is skipped; a current target
/// publishes now; a future target retains its payload and suspends. On wake
/// it publishes and resumes after yield." A publication is made before the
/// statements after its `yield` run, so it stands where they fail (ERR-8).
template <class T, class Scheduler, class Step, class Publish>
void resume(Source<T>& source, datetime now, const Scheduler& scheduler, Step&& step, Publish&& publish,
            std::source_location where = std::source_location::current()) {
    if (source.pending.has_value()) {
        if (source.target != now) {
            return;
        }
        T due = std::move(*source.pending);
        source.pending.reset();
        const CallSite site{CallSite::current.line() ? CallSite::current : source.pending_at};
        publish(std::move(due));
    }
    while (true) {
        std::optional<Yielded<T>> next = step();
        if (!next.has_value()) {
            return;
        }
        if (next->where.line()) {
            where = next->where;
        }
        datetime target{};
        if (const duration* after = std::get_if<duration>(&next->time)) {
            if (*after < duration::zero()) {
                fail(codes::negative_duration, "a `yield` after a negative duration", where);
            }
            target = add__datetime_duration(now, *after, where);
        } else {
            target = std::get<datetime>(next->time);
        }
        if (source.previous.has_value() && target <= *source.previous) {
            fail(codes::non_increasing_time, "a `yield` at a time that is not after the one before it",
                 where);
        }
        source.previous = target;
        // SOURCE-3: "A past absolute target is skipped", and the body goes on
        // to its next `yield`. hgraph's `NodeScheduler` refuses a wake at a
        // time already past and says so (hgraph#2001), but asks nothing of the
        // body, so this driver skips the target itself.
        if (target < now) {
            continue;
        }
        if (target == now) {
            const CallSite site{CallSite::current.line() ? CallSite::current : next->where};
            publish(std::move(next->value));
            continue;
        }
        source.pending = std::move(next->value);
        source.pending_at = next->where;
        source.target = target;
        scheduler.schedule(target);
        return;
    }
}

} // namespace hglrt
