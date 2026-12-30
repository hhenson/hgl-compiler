// A window, `rolling_window<V, Max, Min>` (the language's TYPE-11, core's
// END-9): hgraph's `TSW` of a tick count and `TSWDuration` of a duration,
// read as HGL reads one.
//
// hgraph's window holds its arrivals oldest first. A tick count drops its
// oldest value only at an arrival; in one of a duration a value is held
// while its age is at most the maximum, and leaves one smallest step later,
// in a cycle of its own, a value arriving then or not, where the window
// ticks (hgraph's runtime wakes the window's owner's output for each exit);
// `valid` holds once it has held a value, emptied by exits too; `all_valid`
// holds at its minimum; its delta is the value that arrived, except at
// branch entry (CTRL-2), and none when a value only left. It keeps the
// value that left in the cycle, `removed_value`. At an exit,
// `last_modified` is the exit's time.
//
// One read differs, and is guarded here: TYPE-11 has "A read of [a window's
// value] before the window is `all_valid` fails with `value.unset_read`, or
// gives an `err` of an `error` with that code where its place takes a
// `result<list<V>, error>`", where hgraph reads the values held whatever
// the minimum. `window_value` and `window_value_checked` stand for that
// read, and `tests/hgraph_window_read.cpp` shows hgraph's own.
#pragma once

#include <hglrt/checked.h>
#include <hglrt/collection_operations.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/ts_output/apply_value.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>
#include <hgraph/types/value/value_builder.h>

#include <cstddef>
#include <cstdint>
#include <expected>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>

namespace hglrt {

namespace detail {
/// TYPE-11, CTRL-2, END-3: an input can sample through a rebind, or a
/// publisher can copy the whole window into owned storage. In both cases the
/// reader sees the values held alone: neither a coincident arrival nor what
/// left in the cycle.
inline bool window_sampled(const auto& view) {
    if constexpr (requires { view.base().delta_is_sampled_rebind(); }) {
        if (view.base().delta_is_sampled_rebind()) {
            return true;
        }
    }
    return view.data_view().replaced(view.evaluation_time());
}

/// Whether a value arrived in the window in the cycle, for this reader.
inline bool window_has_arrival(const auto& view) {
    // END-9: on an expiry alone hgraph supplies no arrival.
    return !window_sampled(view) && view.delta_value().has_value();
}

/// What arrives at a window of `V`, as its delta (END-9: "`delta_value(x)` of a
/// window is the value that arrived in the cycle (the language's TYPE-16)"):
/// the V itself.
template <class V>
struct window_arrival {
    using type = V;

    static type of(const V& value) { return value; }
    static const V& value(const type& delta) { return delta; }
};

/// TYPE-11: "For a nullable V the delta is `delta<atomic<V>>` ... It holds what
/// arrived, a null among them, so that a null that arrives is told from no
/// change". hgraph holds each value of such a window as the library's own
/// optional (nullables.h), one present value whether or not it holds
/// anything, so that a null is an arrival and counts as one.
template <class W>
struct window_arrival<std::optional<W>> {
    using type = nullable_delta<W, W>;

    static type of(const std::optional<W>& value) { return type::of(value); }
    static const std::optional<W>& value(const type& delta) { return delta.value; }
};

/// What a window of `V` is read as, for its tick count's form and its
/// duration's alike (END-3, END-9).
template <class V>
struct window_read {
    using delta_type = typename window_arrival<V>::type;

    /// The value that arrived in the cycle: hgraph's delta of a window is
    /// that value.
    template <class E>
    static delta_type delta(const E& window) {
        return window_arrival<V>::of(viewed(window).delta_value().template checked_as<V>());
    }

    /// TYPE-11: a window can tick without an arrival.
    template <class E>
    static bool has_delta(const E& window) {
        return window_has_arrival(viewed(window));
    }

    /// TIME-7: a value left the window in the cycle and none arrived, for a
    /// reader that held the window before.
    template <class E>
    static bool only_departures(const E& window) {
        const auto& view = viewed(window);
        return view.modified() && !window_sampled(view) && !view.delta_value().has_value() &&
               view.data_view().has_removed_value(view.evaluation_time());
    }

    /// END-9: "`all_valid(x)` where it holds at least its minimum: of a
    /// tick count, that many values; of a duration, values whose arrival
    /// times span at least the minimum ... A minimum of zero is held by the
    /// first value, and an empty window is not all valid": hgraph's own.
    template <class E>
    static bool all_valid(const E& window) {
        return present(window) && viewed(window).all_valid();
    }
};

/// Whether the hgraph schema `S` is a window's.
template <class S>
struct is_window : std::false_type {};
template <class V, std::size_t Max, std::size_t Min>
struct is_window<hgraph::TSW<V, Max, Min>> : std::true_type {};
template <class V, std::int64_t Max, std::int64_t Min>
struct is_window<hgraph::TSWDuration<V, Max, Min>> : std::true_type {};

/// The values the window `window` holds, oldest first, whatever its
/// minimum.
template <class E>
list<typename schema_of<E>::value_type> held(const E& window) {
    using V = typename schema_of<E>::value_type;
    const hgraph::TSWDataView data = viewed(window).data_view();
    list<V> values;
    values.reserve(data.size());
    for (std::size_t index = 0; index < data.size(); ++index) {
        values.push_back(data.at(index).template checked_as<V>());
    }
    return values;
}
} // namespace detail

/// A window of a tick count, hgraph's `TSW` (END-9).
template <class V, std::size_t Max, std::size_t Min>
struct endpoint_read<hgraph::TSW<V, Max, Min>> : detail::window_read<V> {};

/// A window of a duration, hgraph's `TSWDuration` (END-9).
template <class V, std::int64_t Max, std::int64_t Min>
struct endpoint_read<hgraph::TSWDuration<V, Max, Min>> : detail::window_read<V> {};

/// An hgraph view of a window: an input, an output, or a child of either.
template <class E>
concept window_view = detail::is_window<schema_of<E>>::value;

/// The whole read of a window when used as a child's payload, or no
/// value before it is all valid (TYPE-11).
template <class S>
    requires detail::is_window<S>::value
struct schema_value<S> {
    using type = list<typename S::value_type>;
};
template <class S>
    requires detail::is_window<S>::value
struct whole<S> {
    template <class E>
    static std::optional<schema_value_t<S>> read(const E& window) {
        if (!fn_all_valid(window)) {
            return std::nullopt;
        }
        return detail::held(window);
    }
};

/// The V of the window view `E`.
template <window_view E>
using window_value_t = typename schema_of<E>::value_type;

/// `return value` or `out = value` to a window result (TIME-7: "A result of
/// `rolling_window<V, Max, Min>` takes a V, which arrives, and nothing
/// else"; END-9: "A node publishes a V to a window, which arrives"): `value`
/// arrives at the window, which drops its oldest value where it is a full
/// window of a tick count.
template <window_view E>
void window_push(const E& window, const window_value_t<E>& value) {
    window.push(value);
}

/// TIME-7: "One of a nullable V takes its delta as well, `delta<f64?>(value:
/// 1.0)` or `delta<f64?>()`, as the arrival it holds".
template <window_view E, class W>
    requires std::is_same_v<window_value_t<E>, std::optional<W>>
void window_push(const E& window, const nullable_delta<W, W>& delta) {
    window.push(delta.value);
}

namespace detail {
/// hgraph's value of the window form `S` that holds `samples`, oldest first:
/// the list of them.
template <class S>
hgraph::Value window_samples(const schema_value_t<S>& samples) {
    const auto* schema = hgraph::schema_descriptor<S>::ts_meta();
    hgraph::ListBuilder built{hgraph::ValuePlanFactory::instance().type_for(schema->value_type),
                              *schema->value_schema};
    for (const auto& sample : samples) {
        built.push_back(hgraph::Value{static_cast<typename S::value_type>(sample)}.view());
    }
    return built.build();
}
} // namespace detail

/// TIME-7, TYPE-11: a window's change in a parent's publication is one
/// arrival. The window endpoint retains the samples across publications. A
/// parent read whole and published again gives the samples it held.
template <class S>
    requires detail::is_window<S>::value
struct publisher<S> {
    template <class O>
    static void whole(const O& window, const schema_value_t<S>& samples, std::source_location) {
        hgraph::apply_current_value(window.base(), detail::window_samples<S>(samples).view());
    }
    template <class O>
    static void change(const O& window, const typename endpoint_read<S>::delta_type& delta,
                       std::source_location) {
        window_push(window, delta);
    }
    /// A V written to a window that is a part of another value, where its
    /// delta is another type: a T or a null for a `T?` (`publish_as_form`).
    template <class O>
    static void arrival(const O& window, const typename S::value_type& value) {
        window_push(window, value);
    }
};

/// END-4, END-9: bare hgraph invalidation retains window history. Clear
/// it first. A clear discards the samples without reporting an eviction
/// and lets a same-cycle push carry its own delta. Replacing with an empty
/// sample would mark that push as part of a sample too (TYPE-11).
inline void window_invalidate(const hgraph::TSWOutputView& window) {
    if (!window.valid() && window.empty()) {
        return;
    }
    const auto now = window.evaluation_time();
    const auto withdraw = [&] { static_cast<void>(window.base().begin_mutation(now).invalidate()); };
    if (window.modified()) {
        // A same-cycle arrival or expiry already used the window's write.
        withdraw();
    }
    window.begin_mutation(now).clear();
    withdraw();
}

/// The arrival that a node's evaluation makes at its window result, held
/// while the node's handlers run and made once they have run. END-5:
/// "Further writes to the already modified endpoint in the same evaluation
/// update its publication without notifying again"; TYPE-11: "A window takes
/// at most one value a cycle". So each `return value` and `out = value` of
/// the evaluation holds its value in place of the one written before it, and
/// the last arrives, once: one arrival, which pushes out the oldest value of
/// a full window of a tick count once. (hgraph takes one arrival at a window
/// in an evaluation: a second push fails inside it.)
///
/// It refers to the evaluation's view of the result, and lives in that
/// evaluation alone.
template <window_view E>
class WindowArrival {
  public:
    explicit WindowArrival(const E& window) : window_(window) {}
    WindowArrival(const WindowArrival&) = delete;
    WindowArrival& operator=(const WindowArrival&) = delete;

    /// `return value` or `out = value`: `value` is the cycle's arrival, in
    /// place of any written before it in the evaluation.
    void hold(const window_value_t<E>& value, std::source_location where = std::source_location::current()) {
        invalidation_.admit(window_, value, where);
        // A null of a nullable V is held as the arrival it is (TYPE-11).
        held_.emplace(value);
        preview_.reset();
    }

    /// The same of a nullable V's delta (TIME-7).
    template <class W>
        requires std::is_same_v<window_value_t<E>, std::optional<W>>
    void hold(const nullable_delta<W, W>& delta, std::source_location where = std::source_location::current()) {
        hold(delta.value, where);
    }

    /// TIME-7 and END-9: observe the retained window with the last
    /// staged arrival. hgraph applies the arrival to a detached copy,
    /// leaving the graph output's one push for the end of the evaluation.
    E observe() {
        const auto now = window_.evaluation_time();
        if (!held_) {
            return E{window_.base().borrowed_ref(), now};
        }
        if (!preview_) {
            // Branch writers borrow their result through a target link.
            // Resolve it before copying the owned window's history.
            const auto source = hgraph::resolve_forwarding_source(window_.base().borrowed_ref());
            if (!source.bound() || source.forwarding() ||
                source.data_view().data() != source.output()->data_view().data()) {
                throw std::logic_error("a staged window read needs a bound window output root");
            }
            hgraph::TSOutput detached{*source.output()};
            const E view{detached.view(now), now};
            window_push(view, *held_);
            preview_.emplace(std::move(detached));
        }
        return E{preview_->view(now), now};
    }

    /// The value awaiting publication in this evaluation, if written.
    const std::optional<window_value_t<E>>& pending() const { return held_; }

    /// The live result used for observations before an arrival is held.
    const E& published() const { return window_; }

    /// END-4: withdraw even a pending first publication. No write follows in
    /// this evaluation (TIME-7), and one of a later cycle starts a fresh
    /// history. Repeated withdrawals alone stay silent.
    void invalidate() {
        invalidation_.mark();
        held_.reset();
        preview_.reset();
        window_invalidate(window_);
    }

    /// Runs `handlers`, the node's handlers, then makes the arrival held, where
    /// one was written. Where the handlers fail, the arrival held is made
    /// before the failure goes on (ERR-8: "Earlier writes remain visible").
    template <class Handlers>
    void run(Handlers&& handlers) {
        try {
            std::forward<Handlers>(handlers)();
        } catch (...) {
            arrive();
            throw;
        }
        arrive();
    }

  private:
    /// Pushes the value held, where there is one.
    void arrive() {
        if (held_.has_value()) {
            const window_value_t<E> value = std::move(*held_);
            held_.reset();
            preview_.reset();
            window_push(window_, value);
        }
    }

    const E& window_;
    std::optional<window_value_t<E>> held_{};
    std::optional<hgraph::TSOutput> preview_{};
    Invalidation invalidation_{};
};

/// END-1 and TIME-7: the pending arrival makes the result valid.
template <window_view E>
bool fn_valid(const WindowArrival<E>& arrival) {
    return arrival.pending().has_value() || fn_valid(arrival.published());
}

/// FN-12, TYPE-11: a list borrowed for one synchronous value call.
/// TSWDataView indexes live samples oldest first, across wraparound and
/// duration expiry. Never retain the view in a publication.
template <class V>
class window_samples {
  public:
    explicit window_samples(hgraph::TSWDataView data) : data_(std::move(data)), size_(data_.size()) {}

    std::size_t size() const { return size_; }
    decltype(auto) operator[](std::size_t index) const {
        return data_.at(index).template checked_as<V>();
    }

    struct iterator {
        const window_samples* samples;
        std::size_t index;

        decltype(auto) operator*() const { return (*samples)[index]; }
        iterator& operator++() {
            ++index;
            return *this;
        }
        bool operator==(const iterator&) const = default;
    };

    iterator begin() const { return {this, 0}; }
    iterator end() const { return {this, size_}; }

    /// FN-7, TYPE-11: an owning result takes the selected samples.
    operator list<V>() const {
        list<V> values;
        values.reserve(size_);
        for (const auto& value : *this) {
            values.push_back(value);
        }
        return values;
    }

  private:
    hgraph::TSWDataView data_;
    std::size_t size_;
};

/// EXPR-2: an ordinary list may change during the next operand.
template <class V>
list<V> list_operand_snapshot(const list<V>& values) {
    return values;
}

/// A borrowed input window is stable throughout synchronous value code.
template <class V>
const window_samples<V>& list_operand_snapshot(const window_samples<V>& values) {
    return values;
}

/// EXPR-7: use the ordinary list bounds and negative index rules.
template <class V>
decltype(auto) item(const window_samples<V>& samples, i64 index,
                    std::source_location where = std::source_location::current()) {
    return samples[detail::list_position(index, samples.size(), where)];
}

/// COLL-1: a length read needs no member access.
template <class V>
i64 len_list_T_(const window_samples<V>& samples,
                std::source_location where = std::source_location::current()) {
    return detail::checked_length(samples.size(), where);
}

/// TYPE-11: the same minimum as an owning read, including in a hook.
template <window_view E>
window_samples<window_value_t<E>> borrow_window(
    const E& window, std::source_location where = std::source_location::current()) {
    if (!fn_all_valid(window)) {
        unset_read("a window that is not all valid is read", where);
    }
    return window_samples<window_value_t<E>>{detail::viewed(window).data_view()};
}

/// A read of a window's value in a hook or for a lifted helper (TYPE-11,
/// END-9): "a `list<V>` of the values held, oldest first. Before the window
/// is all valid that read fails with `value.unset_read`". hgraph reads the
/// values held at any size, which this guards.
template <window_view E>
list<window_value_t<E>> window_value(const E& window,
                                     std::source_location where = std::source_location::current()) {
    if (!fn_all_valid(window)) {
        unset_read("a window that is not all valid is read", where);
    }
    return detail::held(window);
}

/// The same read where its place expects `result<list<V>, error>` (TYPE-11,
/// ERR-14): `ok` of the values held, oldest first, or, before the window is
/// all valid, "an `err` of an `error` with that code".
template <window_view E>
result<list<window_value_t<E>>> window_value_checked(const E& window) {
    if (!fn_all_valid(window)) {
        return detail::unset_result("a window that is not all valid is read");
    }
    return detail::held(window);
}

/// `removed_value<V, Max, Min>(input: endpoint<rolling_window<V, Max, Min>>)`
/// where its place expects `result<V, error>`, the only place it is read in
/// (END-9: "`removed_value(x)` is the value that left the window in the
/// cycle: in one of a tick count, the oldest value an arrival pushes out; in
/// one of a duration, the value that leaves by age, a value arriving then or
/// not. It is read only where its place expects a `result<V, error>`, and
/// gives `ok` of that value, or an `err` coded `value.unset_read` where none
/// left"): hgraph's `removed_value` of the window, which it keeps for the
/// cycle. For a reader that samples the window in the cycle none left, though
/// one did for a reader that follows it (TYPE-11, ERR-14).
template <window_view E>
result<window_value_t<E>> fn_removed_value_checked(const E& window) {
    if (!detail::present(window)) {
        return detail::unset_result("no value left the window in the cycle");
    }
    const auto& view = detail::viewed(window);
    const hgraph::TSWDataView data = view.data_view();
    const hgraph::DateTime now = view.evaluation_time();
    if (detail::window_sampled(view) || !data.has_removed_value(now)) {
        return detail::unset_result("no value left the window in the cycle");
    }
    return data.removed_value(now).template checked_as<window_value_t<E>>();
}

} // namespace hglrt
