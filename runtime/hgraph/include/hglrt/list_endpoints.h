// The temporal form of a list (TYPE-9, TYPE-10): what the generated code
// calls to read one, to read and wire a child of one, to
// publish to one, and to read what one published in a cycle as HGL's delta
// (TYPE-16, TIME-1, TIME-7, TIME-9; core's END-3, END-7, END-8).
//
// A growing `list<V>` is hgraph's `TSL<S>`, of the size `unbounded_tsl_size`,
// a child for each position, S the temporal form of V; a `list<V, N>` is
// `TSL<S, N>`, including N = 0. A tuple's form is structs.h's.
//
// TIME-7, TIME-9 and TYPE-16: a list with no positions becomes valid and
// ticks on its first empty publication, whole or by delta. Repeating that
// publication is quiet. A list that still has positions but has lost every
// value is invalid. Invalidation empties a growing list. The delta names
// each updated position, each that lost its value (including a dropped
// tail), and the new size when it changes.
//
// A list's value is `schema_value<S>`, an `hglrt::list` or a `std::array`;
// it is read whole through `whole<S>`, published through `publisher<S>`, and
// read as its delta through `endpoint_read<S>` (endpoints.h), and each of its
// elements through the element's own form's (TYPE-9): a scalar's or a
// nullable's (endpoints.h), a list's (here), a struct's or a tuple's
// (structs.h).
#pragma once

#include <hglrt/calls.h>

#include <hglrt/checked.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/given.h>
#include <hglrt/values.h>
#include <hglrt/windows.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <format>
#include <limits>
#include <optional>
#include <source_location>
#include <string>
#include <type_traits>
#include <unordered_map>
#include <utility>

namespace hglrt {

// Defined in key_ticks.h, which uses element_port for fixed list children.
namespace key_ticks {
template <class S>
detail::GivenChoice watch_choice(hgraph::Wiring&, const detail::GivenChoice&, const hgraph::WiringPortRef*,
                                 const hgraph::WiringPortRef*);
} // namespace key_ticks

// ---- The shapes of the forms ------------------------------------------------

namespace detail {

/// What a list's schema `S` is: its element's schema, whether it grows, and
/// a fixed list's size.
template <class S>
struct list_schema : std::false_type {};
template <class C, auto N>
struct list_schema<hgraph::TSL<C, N>> : std::true_type {
    static_assert(std::is_integral_v<decltype(N)>, "hglrt: a list's size is a number");
    using element = C;
    /// TYPE-10: "`list<T>` denotes a growing shape", hgraph's `TSL` of
    /// `unbounded_tsl_size`.
    static constexpr bool growing = static_cast<std::size_t>(N) == hgraph::unbounded_tsl_size;
    static constexpr std::size_t size = growing ? 0 : static_cast<std::size_t>(N);
};

} // namespace detail

/// A growing list's value is an `hglrt::list` of its element's, and a fixed
/// one's a `std::array` (TYPE-10): a fixed list of size zero's the empty one.
template <class C, auto N>
struct schema_value<hgraph::TSL<C, N>> {
    using type =
        std::conditional_t<detail::list_schema<hgraph::TSL<C, N>>::growing, list<schema_value_t<C>>,
                           std::array<schema_value_t<C>, detail::list_schema<hgraph::TSL<C, N>>::size>>;
};

// ---- Children (TIME-1, TIME-9) --------------------------------------------

namespace detail {

/// The position that `index` names in a list of `Shape` that holds `held`
/// positions, counted from the start (EXPR-3, EXPR-7).
template <class Shape>
i64 place_from_start([[maybe_unused]] std::size_t held, i64 index, std::source_location where) {
    if constexpr (Shape::growing) {
        return index >= 0 ? index : static_cast<i64>(list_position(index, held, where));
    } else {
        return static_cast<i64>(list_position(index, Shape::size, where));
    }
}

} // namespace detail

/// The position that `index` names in the temporal list `values`, a view or a
/// child of one, counted from the start, and fails as `child` does. It reads at
/// most the list's size, so it can be asked before a write extends the list
/// (`Invalidation::admit`).
template <class E>
    requires detail::list_schema<schema_of<E>>::value
i64 list_place([[maybe_unused]] const E& values, i64 index,
               std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<schema_of<E>>;
    std::size_t held = 0;
    if constexpr (Shape::growing) {
        // Only an index from the end needs the size.
        if (index < 0 && detail::present(values)) {
            held = detail::viewed(values).size();
        }
    }
    return detail::place_from_start<Shape>(held, index, where);
}

/// `values[index]`, the child at `index` of the temporal list `values`, a
/// view or a child of one (TIME-1, TIME-9): an endpoint whether or not it is
/// valid. A position past a growing list's end is a child that is not valid,
/// as one between its positions that holds no value is (TYPE-16). Negative
/// indices count from the end (EXPR-7). An index before the first position,
/// or at or past a fixed list's size, fails with `value.index_out_of_range`
/// (EXPR-3).
template <class E>
    requires detail::list_schema<schema_of<E>>::value
auto child(const E& values, i64 index, std::source_location where = std::source_location::current()) {
    using View = std::remove_cvref_t<decltype(std::declval<const detail::viewed_t<E>&>()[std::size_t{}])>;
    const std::size_t held = detail::present(values) ? detail::viewed(values).size() : 0;
    const auto position = static_cast<std::uint64_t>(
        detail::place_from_start<detail::list_schema<schema_of<E>>>(held, index, where));
    if constexpr (detail::staged_place<detail::viewed_t<E>>) {
        // TIME-7: what an evaluation holds says itself which positions are there.
        return detail::viewed(values)[static_cast<std::size_t>(position)];
    } else {
        if (position >= held) {
            return Child<View>{};
        }
        return Child<View>{detail::viewed(values)[static_cast<std::size_t>(position)]};
    }
}

// ---- Reading whole (TIME-1, FN-12) -----------------------------------------

namespace detail {

/// What a position of a growing list of `V` that holds no value reads as in
/// the whole list (TIME-1's table): NaN for an `f64`, null for a `V?`, and
/// none for any other.
template <class V>
std::optional<V> hole() {
    if constexpr (std::is_same_v<V, f64>) {
        return std::numeric_limits<f64>::quiet_NaN();
    } else if constexpr (is_optional<V>::value) {
        return V{};
    } else {
        return std::nullopt;
    }
}

/// The value of the child `child`, of the schema `C`, in a whole fixed list:
/// null for an optional child that is not valid, and otherwise its
/// own whole read.
template <class C, class V>
std::optional<schema_value_t<C>> part(const V& child) {
    if constexpr (nullable_schema<C>::value) {
        if (!fn_valid(child)) {
            return schema_value_t<C>{};
        }
    }
    return read_whole(child);
}

} // namespace detail

template <class C, auto N>
struct whole<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using V = schema_value_t<C>;

    /// TIME-1: as `read` takes each position, a hole of a growing list among them.
    template <class E>
    static bool can_read(const E& endpoint) {
        if constexpr (Shape::growing) {
            if (!fn_valid(endpoint)) {
                return false;
            }
        } else if (!endpoint_read<hgraph::TSL<C, N>>::all_valid(endpoint)) {
            return false;
        }
        const auto& view = detail::viewed(endpoint);
        const std::size_t size = Shape::growing ? view.size() : Shape::size;
        for (std::size_t index = 0; index < size; ++index) {
            const auto element = view[index];
            if constexpr (Shape::growing) {
                if (!fn_valid(element)) {
                    if (!detail::hole<V>().has_value()) {
                        return false;
                    }
                    continue;
                }
            }
            if (!detail::readable(element)) {
                return false;
            }
        }
        return true;
    }

    template <class E>
    static std::optional<schema_value_t<hgraph::TSL<C, N>>> read(const E& endpoint) {
        if constexpr (Shape::growing) {
            if (!fn_valid(endpoint)) {
                return std::nullopt;
            }
            const auto& view = detail::viewed(endpoint);
            list<V> out;
            out.reserve(view.size());
            for (std::size_t index = 0; index < view.size(); ++index) {
                const auto element = view[index];
                std::optional<V> read = fn_valid(element) ? detail::read_whole(element) : detail::hole<V>();
                if (!read.has_value()) {
                    return std::nullopt;
                }
                detail::count_copy();
                out.push_back(std::move(*read));
            }
            return out;
        } else {
            if (!endpoint_read<hgraph::TSL<C, N>>::all_valid(endpoint)) {
                return std::nullopt;
            }
            const auto& view = detail::viewed(endpoint);
            std::array<V, Shape::size> out{};
            for (std::size_t index = 0; index < Shape::size; ++index) {
                std::optional<V> read = detail::part<C>(view[index]);
                if (!read.has_value()) {
                    return std::nullopt;
                }
                detail::count_copy();
                out[index] = std::move(*read);
            }
            return out;
        }
    }
};

// ---- Validity and deltas (TIME-9, TYPE-16; core's END-3, END-7) ------------

namespace detail {

/// Whether a valid position `child` of the form `C` has a delta to report in a
/// list the reader was given (`mode` is not `kept`): any other form's value,
/// and a window's arrival only where the reader held no list before (TYPE-11,
/// TIME-10, END-3). A window the old list also held keeps its producer through
/// a switch, so hgraph reports no rebind and admits the arrival of the cycle,
/// even its first; the reader holds that value rather than receiving it, as at
/// a sampled rebind (`window_has_arrival`).
template <class C, class P>
bool position_has_delta(const P& child, taking mode) {
    if constexpr (is_window<C>::value) {
        return mode != taking::switched && window_has_arrival(viewed(child));
    } else {
        static_cast<void>(child);
        static_cast<void>(mode);
        return true;
    }
}

/// Whether `endpoint`, of the form `C`, has a delta to read where the reader's list
/// stands as `mode` says: a valid one given to the reader, with the delta that
/// position has in it (`position_has_delta`); otherwise a modified one, as
/// `has_delta` has it.
template <class C, class E>
bool has_delta_taking(const E& endpoint, taking mode) {
    if (mode == taking::kept) {
        return has_delta(endpoint);
    }
    return fn_valid(endpoint) && position_has_delta<C>(endpoint, mode);
}

/// The delta of a valid position `child` of the form `C` in a list the reader
/// was given: a list position is given whole as well, as the row it holds is
/// the one the reader was given (TIME-10), whichever of its own positions
/// published; any other form's delta is its plain one.
template <class C, class P>
auto delta_taken(const P& child, taking mode) {
    if constexpr (requires { endpoint_read<C>::delta(child, mode); }) {
        return endpoint_read<C>::delta(child, mode);
    } else {
        return endpoint_read<C>::delta(child);
    }
}

/// The update of the position `child`, of the form `C`, in a list the reader was
/// given (`mode` is not `kept`), or none: the delta of a valid one with a delta
/// there (`position_has_delta`), but for one that the reader held in the list it
/// left and whose delta names no change (CTRL-13.1, TYPE-16c). The delta of a list
/// in it is made once, and says itself whether it names one.
template <class C, class P>
auto update_taken(const P& child, taking mode) -> std::optional<typename endpoint_read<C>::delta_type> {
    if (!fn_valid(child) || !position_has_delta<C>(child, mode)) {
        return std::nullopt;
    }
    if constexpr (requires { endpoint_read<C>::delta(child, mode); }) {
        auto change = endpoint_read<C>::delta(child, mode);
        if (!endpoint_read<C>::taken_names_change(change) && child_held_a_value(child)) {
            return std::nullopt;
        }
        return change;
    } else {
        if constexpr (requires { endpoint_read<C>::names_change(child); }) {
            if (!endpoint_read<C>::names_change(child) && child_held_a_value(child)) {
                return std::nullopt;
            }
        }
        return endpoint_read<C>::delta(child);
    }
}

/// A position whose delta can take its last value without clearing it: a list
/// keeps what each such position held before the cycle (`position_values`).
template <class S>
concept tracked_position = has_parts<S> || sized_entries<S>;

/// A set, whose members `RegrownSets` is about.
template <class S>
inline constexpr bool set_position = false;
template <class K>
inline constexpr bool set_position<hgraph::TSS<K>> = true;

/// TIME-7, END-5: the first validity of each composite position touched
/// this cycle. A dropped slot may no longer be addressable by the reader.
using PositionValues = std::unordered_map<std::size_t, bool>;
const PositionValues* position_values(const hgraph::TSDataView& list, datetime now);
enum class PositionWrite { Supply, Invalidate };
void writing_position(const hgraph::TSOutputView& list, std::size_t index, PositionWrite action);
bool removing_position(const hgraph::TSOutputView& list, std::size_t index);
bool pending_removal(const hgraph::TSOutputView& child);

/// TIME-7: whether the writer that reads `endpoint`, a position with no part,
/// has removed it. The writer sees the removal immediately. Only the SDK
/// notification waits for a possible restoration.
template <class E>
bool removal_pending(const E& endpoint) {
    if constexpr (requires { pending_removal(viewed(endpoint).base()); }) {
        return pending_removal(viewed(endpoint).base());
    } else {
        return false;
    }
}

} // namespace detail

/// A temporal list.
template <class C, auto N>
struct endpoint_read<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using delta_type = list_delta<schema_value_t<hgraph::TSL<C, N>>, typename endpoint_read<C>::delta_type>;

    /// END-7, TIME-9: "`valid` of a collection is true where any element ... is
    /// valid", and "A published empty list ... is valid". hgraph takes a struct
    /// or a tuple for valid once a write reached it, so each element is asked by
    /// its own form.
    template <class E>
    static bool valid(const E& endpoint) {
        if (!endpoint.valid()) {
            return false;
        }
        if constexpr (requires { detail::viewed(endpoint).size(); }) {
            if (detail::viewed(endpoint).size() == 0 && detail::removal_pending(endpoint)) {
                return false;
            }
        }
        if constexpr (requires(const decltype(detail::viewed(endpoint)[0])& child) {
                          endpoint_read<C>::valid(child);
                      }) {
            const auto& view = detail::viewed(endpoint);
            const std::size_t size = view.size();
            for (std::size_t index = 0; index < size; ++index) {
                if (fn_valid(view[index])) {
                    return true;
                }
            }
            return size == 0;
        } else {
            return true;
        }
    }

    /// TIME-7: the list ticks for what left a window in it alone: it keeps its
    /// size and its values, and no other position changed or lost its value.
    template <class E>
    static bool only_departures(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        if (!view.modified()) {
            return false;
        }
        if constexpr (Shape::growing) {
            if (view.size_modified().has_value()) {
                return false;
            }
        }
        const auto removed = view.removed_positions();
        if (removed.begin() != removed.end()) {
            return false;
        }
        detail::Departures parts;
        for (const auto& [index, element] : view.modified_items()) {
            static_cast<void>(element);
            if (!parts.take(view[index])) {
                return false;
            }
        }
        if (!parts.some()) {
            return false;
        }
        if constexpr (detail::tracked_position<C>) {
            // TIME-7, END-5: hgraph names a row that lost its last value in neither
            // range above, so the delta's own removals are asked.
            delta_type change;
            losses(view, change);
            return change.removed.empty();
        } else {
            return true;
        }
    }

    /// END-7, TIME-9: "`all_valid` is true where every one is, by its own
    /// `valid`, one level deep, an optional child aside ... It is true of a
    /// valid empty collection. `all_valid` of a collection that is not valid
    /// is false."
    template <class E>
    static bool all_valid(const E& endpoint) {
        if (!valid(endpoint)) {
            return false;
        }
        if constexpr (detail::nullable_schema<C>::value) {
            return true;
        } else {
            const auto& view = detail::viewed(endpoint);
            for (std::size_t index = 0; index < view.size(); ++index) {
                if (!fn_valid(view[index])) {
                    return false;
                }
            }
            return true;
        }
    }

    /// END-3, TYPE-16, CTRL-2: "`updated`, each changed position with its
    /// delta; `removed`, the positions that lost their value ... and
    /// `size_modified`, set only when the size moves up or down, to the new
    /// size ... The delta read gives the new size where it moves, never a
    /// negative one, and on a shrink names the tail positions it drops in
    /// `removed`": hgraph's own delta of a `TSL`, each position's delta read
    /// as its form reads one. On a sampled rebind the producer's removals and
    /// size delta are not the reader's. One that enters (CTRL-2) observes the
    /// held state from nothing: a growing list reports its nonzero held size
    /// (leaving an empty sample's size null), and no list reports a removal.
    /// One that moved from another list (CTRL-13.2, CTRL-13.4) loses each
    /// position that it held there and that has no value here, and is told the
    /// size where it differs from the size it held.
    template <class E>
    static delta_type delta(const E& endpoint) {
        return delta(endpoint, detail::taking::kept);
    }

    /// The same delta where `mode` says the reader was given a list this
    /// cycle (TIME-10, TYPE-16e.1, END-3, END-10): a `ref` result, a temporal
    /// `if` or a projection that moves, which a list's reader learns from the
    /// designation it also observes (`fn_delta_value` below). Each position that
    /// holds a value is updated, a row of a list of lists as a whole, but for one
    /// that names no change to what the reader held (`update_taken`). A reader
    /// that held another list (`switched`) lost each position that it held there
    /// and that has no value here (CTRL-13.2). One that held none (`bound`) lost
    /// nothing. The removals of the list it was given are that list's. A reader
    /// whose list stayed its own (`kept`) keeps every removal, as the producers
    /// publish them.
    template <class E>
    static delta_type delta(const E& endpoint, detail::taking mode) {
        const auto& view = detail::viewed(endpoint);
        delta_type change;
        if (mode != detail::taking::kept) {
            for (std::size_t index = 0; index < view.size(); ++index) {
                if (auto update = detail::update_taken<C>(view[index], mode)) {
                    change.updated.emplace(static_cast<i64>(index), std::move(*update));
                }
            }
            if constexpr (Shape::growing) {
                sampled(view, change);
            } else if (mode == detail::taking::switched) {
                moved_positions(view, change);
                // A position that both lists take from one source did not move.
                for (const std::size_t index : view.removed_positions()) {
                    if (index < view.size() && !fn_valid(view[index]) &&
                        detail::child_before_cycle(view, index) == detail::Before::Unmoved) {
                        change.removed.insert(static_cast<i64>(index));
                    }
                }
            }
            return change;
        }
        for (const auto& [index, element] : view.modified_items()) {
            static_cast<void>(element);
            const auto child = view[index];
            // TYPE-11: a window can tick with no arrival.
            if (detail::has_update(child)) {
                change.updated.emplace(static_cast<i64>(index), endpoint_read<C>::delta(child));
            }
        }
        losses(view, change);
        return change;
    }

    /// TYPE-16c: whether `delta` has an update, a removal or a size, or a window was
    /// sampled.
    template <class E>
    static bool names_change(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        for (const auto& [index, element] : view.modified_items()) {
            static_cast<void>(element);
            if (detail::keeps_update(view[index])) {
                return true;
            }
        }
        delta_type change;
        losses(view, change);
        return !change.removed.empty() || change.size_modified.has_value();
    }

    /// The same of `change`, the delta of a list given to the reader. Each window in
    /// that is sampled.
    static bool taken_names_change(const delta_type& change) {
        return detail::is_window<C>::value || !change.updated.empty() || !change.removed.empty() ||
               change.size_modified.has_value();
    }

  private:
    /// Adds to `change`, the updates of a list that the reader was not told it was
    /// given, each position that lost its value, and the size where that moved.
    template <class View>
    static void losses(const View& view, delta_type& change) {
        // CTRL-2, TYPE-16, END-3: output views have no input link.
        if constexpr (requires { view.base().delta_is_sampled_rebind(); }) {
            if (view.base().delta_is_sampled_rebind()) {
                sampled(view, change);
                return;
            }
        }
        const std::size_t size = view.size();
        std::size_t before_size = size;
        if constexpr (Shape::growing) {
            before_size = view.base().data_view().as_list().previous_size(view.evaluation_time());
            // TYPE-16e.6: a shrink names each position that it drops, one that
            // held no value too.
            for (std::size_t index = size; index < before_size; ++index) {
                change.removed.insert(static_cast<i64>(index));
            }
        }
        for (const std::size_t index : view.removed_positions()) {
            // TYPE-16e.1, TIME-7: a position that the list grew by in the cycle, or
            // that had no value, lost none, whatever was written to it since.
            if (index >= size || index >= before_size) {
                continue;
            }
            // A list made of separate connections is given position by position.
            const auto before = detail::child_before_cycle(view, index);
            if (before == detail::Before::Held ||
                (before == detail::Before::Unmoved && !detail::child_held_nothing(view[index]))) {
                change.removed.insert(static_cast<i64>(index));
            }
        }
        if constexpr (!Shape::growing) {
            moved_positions(view, change);
        }
        // TIME-7, END-5: a nested delta can lose the last value without
        // clearing the child. Conversely a clear can undo a transient write.
        if constexpr (detail::tracked_position<C>) {
            const auto* before = detail::position_values(view.base().data_view(), view.evaluation_time());
            if (before) {
                for (const auto& [index, held] : *before) {
                    if (index >= size) {
                        continue;
                    }
                    if (held && !fn_valid(view[index])) {
                        change.removed.insert(static_cast<i64>(index));
                    } else {
                        change.removed.erase(static_cast<i64>(index));
                    }
                }
            } else if constexpr (!Shape::growing) {
                // CTRL-13: the result of a selection forwards part by part and has no
                // record of its own. What each part follows says whether it lost.
                for (std::size_t index = 0; index < view.size(); ++index) {
                    if (detail::lost(view, view[index], index)) {
                        change.removed.insert(static_cast<i64>(index));
                    } else {
                        change.removed.erase(static_cast<i64>(index));
                    }
                }
            } else {
                // MAP-1, END-5: a row with a writer of its own can lose its last
                // value with no clear of the row. hgraph calls such a row unmodified,
                // and its list still records that it was written.
                const auto rows = view.base().data_view().as_list();
                for (const std::size_t index : rows.modified_indices()) {
                    if (index < size && detail::lost(view, view[index], index)) {
                        change.removed.insert(static_cast<i64>(index));
                    }
                }
            }
        }
        if constexpr (Shape::growing) {
            if (const std::optional<std::size_t> moved = view.size_modified(); moved.has_value()) {
                change.size_modified = static_cast<i64>(*moved);
            }
        }
    }

    /// CTRL-2, CTRL-13: adds to `change`, the updates of a list that the reader
    /// samples, what it lost and the size where that is news to it.
    template <class View>
    static void sampled(const View& view, delta_type& change) {
        std::optional<detail::ListBefore> before;
        if constexpr (requires { detail::list_before(view.base()); }) {
            before = detail::list_before(view.base());
        }
        if (before.has_value()) {
            for (const std::size_t index : before->held) {
                if (index >= view.size() || !fn_valid(view[index])) {
                    change.removed.insert(static_cast<i64>(index));
                }
            }
        }
        if constexpr (Shape::growing) {
            const std::size_t held = before.has_value() ? before->size : 0;
            if (const std::size_t size = view.size(); size != held) {
                change.size_modified = static_cast<i64>(size);
            }
        }
    }

    /// CTRL-13.2: adds to `change` each position whose own source moved from one
    /// that held a value to one that holds none. The new one may be quiet.
    template <class View>
    static void moved_positions(const View& view, delta_type& change) {
        for (std::size_t index = 0; index < view.size(); ++index) {
            if (!fn_valid(view[index]) && detail::child_before_cycle(view, index) == detail::Before::Held) {
                change.removed.insert(static_cast<i64>(index));
            }
        }
    }
};

/// `delta_value` of an endpoint that is a fixed list, or a position of one,
/// whose reader also observes the list it is given, `designation` (TIME-10,
/// TYPE-16e.1, END-3, END-10): a `REF` input on the same port, modified where
/// the reader is bound to a list or given another one, and quiet where the same
/// list is designated again. `held` says the reader held a designation before
/// this cycle. The plain form does not know either: the links of a list that
/// moved and of one that kept its producers look alike (CTRL-2).
template <class E>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
endpoint_delta_t<E> fn_delta_value_as(const E& endpoint, detail::taking mode,
                                      std::source_location where = std::source_location::current()) {
    if (!detail::has_delta_taking<schema_of<E>>(endpoint, mode)) {
        unset_read("the delta of an endpoint that has none in the cycle is read", where);
    }
    return detail::delta_taken<schema_of<E>>(endpoint, mode);
}

/// `fn_delta_value_as` with the standing the designation says.
template <class E, class D>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
endpoint_delta_t<E> fn_delta_value(const E& endpoint, const D& designation, bool held,
                                   std::source_location where = std::source_location::current()) {
    return fn_delta_value_as(endpoint, detail::taking_of(designation.modified(), held), where);
}

/// The same where the place takes `result<delta<T>, error>` (ERR-14).
template <class E>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
result<endpoint_delta_t<E>> fn_delta_value_checked_as(const E& endpoint, detail::taking mode) {
    if (!detail::has_delta_taking<schema_of<E>>(endpoint, mode)) {
        return detail::unset_result("the delta of an endpoint that has none in the cycle is read");
    }
    return detail::delta_taken<schema_of<E>>(endpoint, mode);
}

/// `fn_delta_value_checked_as` with the standing the designation says.
template <class E, class D>
    requires requires(const E& endpoint) { endpoint_read<schema_of<E>>::delta(endpoint); }
result<endpoint_delta_t<E>> fn_delta_value_checked(const E& endpoint, const D& designation, bool held) {
    return fn_delta_value_checked_as(endpoint, detail::taking_of(designation.modified(), held));
}

/// How the reader of a list whose designation is `designation` stands to the
/// list this cycle (TIME-10, END-8). A helper the reader calls with a position
/// of the list is told it (`BoundChild`).
template <class D>
detail::taking fn_taking(const D& designation, bool held) {
    return detail::taking_of(designation.modified(), held);
}

/// `modified` of a position of a list whose reader observes the list it is
/// given (TIME-10, TYPE-11, END-8): a valid position of a list given to the
/// reader is modified for it, quiet as it may be, as the reader observes it
/// from nothing. That holds for a window too: its modification is separate
/// from its delta, whose arrival is not given (`position_has_delta`). A
/// position of a list the reader keeps is modified where hgraph says so, and
/// a quiet one stays silent.
template <class E, class D>
bool fn_modified(const E& endpoint, const D& designation, bool held) {
    return fn_modified_sampled(endpoint, fn_taking(designation, held) != detail::taking::kept);
}

/// The number of designations made of a list, `designation`, including this
/// cycle's (TIME-10, TYPE-16e.1): a `REF` input holds no history, so a node that
/// reads a fixed list's delta takes this count beside its observer, to know a
/// designation made after an earlier one from the first, whichever cycle the
/// node first evaluates in.
template <class S>
struct DesignationCount {
    static constexpr auto name = "hgl.designation_count";

    static void eval(hgraph::In<"designation", hgraph::REF<S>, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<hgraph::TS<hgraph::Int>> out) {
        out.set(out.valid() ? out.value().template checked_as<hgraph::Int>() + 1 : hgraph::Int{1});
    }

    /// The count of the designations of `list`, as a port.
    static hgraph::Port<hgraph::TS<hgraph::Int>> wire(hgraph::Wiring& wiring, const hgraph::Port<S>& list) {
        return ::hglrt::shared_node<DesignationCount<S>>(wiring, list);
    }
};

// ---- Publishing (TIME-7, TYPE-16) ------------------------------------------

namespace detail {

/// END-4: a child of an output loses its value.
template <class O>
void invalidated(const O& child) {
    if constexpr (staged_place<O>) {
        child.invalidate();
    } else if constexpr (window_view<O>) {
        // TYPE-11, END-4: reusing a position starts with no held samples.
        window_invalidate(child);
    } else {
        fn_invalidate(child);
    }
}

/// END-4, END-10, TIME-10: `child`, a dictionary's entry or a list's position,
/// is about to leave its collection. Clear it and all it holds first. hgraph
/// keeps the output of a dropped child readable until the cycle ends and tells
/// no reader, so an ordinary reader that a saved reference bound to it would
/// use the dropped value in that cycle. The clear wakes that reader, once. The
/// reference itself is not written, and a `ref` follower stays quiet.
void withdraw_leaving(const hgraph::TSOutputView& child);

/// `withdraw_leaving` of the entry of `key`, where `dictionary` holds it.
void withdraw_leaving_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key);

/// Clear an invalid growing list's remaining extent, including those
/// inside fixed children that lost every value (IDX-7, TIME-10).
void clear_vacant_sizes(const hgraph::TSOutputView& part);

/// Drops the positions of the growing `list` from `size` on, and clears them for
/// the readers of a saved reference, as `withdraw_leaving` does an entry
/// (TIME-10, END-10, SET-1, MAP-1). A valid empty child, and a valid set with its
/// members, keeps its value if given again before the writer's evaluation ends
/// (TIME-7, END-5).
void withdraw_tail(const hgraph::TSOutputView& list, std::size_t size);

/// What becomes of the members of a set at a position that is dropped and given
/// again in one evaluation. `Net` leaves them for a caller that then publishes the
/// position whole or clears it, so that the set ticks for its net change alone
/// (END-5). `Clear` takes them, for a caller that writes to a new child.
enum class RegrownSets { Clear, Net };

/// Gives the growing `list` the size `size`. A position dropped earlier in the
/// cycle comes back as `withdraw_tail` left it, so an empty child given again
/// stays valid and quiet (TIME-7, END-5). hgraph clears it unless asked to keep
/// it (hgraph#2687).
void resize_keeping(const hgraph::TSOutputView& list, std::size_t size, RegrownSets sets = RegrownSets::Clear);

/// Tells the enclosing list that `part`, a position dropped and given again in
/// one evaluation, lost its earlier value when `withdraw_tail` cleared it
/// (TIME-7, TYPE-16).
void revived(const hgraph::TSOutputView& part);

/// `withdraw_leaving` of what `target` holds, at any depth, and `source`, whose
/// delta it is given next, no longer has. hgraph's `forward_delta` drops it.
void withdraw_lost(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// Clears what `part` still holds of a position or an entry that was dropped
/// and is given again in one evaluation (TIME-7: it is a new one). hgraph's
/// `invalidate` leaves alone a fixed list that is not valid, though a growing
/// list in it that lost every value still has its size (TYPE-16), so that size
/// is cleared apart. An empty collection, a `list<V, 0>` among them, holds
/// nothing to clear, and stays as it is: an empty value given again changes
/// nothing (END-5). A part that held no value lost none, and its parent's
/// `removed` does not name it (TIME-7).
void renewed(const hgraph::TSOutputView& part);

/// Whether a growing list in the struct, tuple or fixed list `part` has
/// positions and a value in none of them (TYPE-16).
[[nodiscard]] bool keeps_size(const hgraph::TSOutputView& part);

/// The same of a child of any form: one with parts by its schema, through its
/// `base()`; a scalar's or a reference's, which has none, by its value alone.
template <class O>
void renewed_child(const O& child) {
    if constexpr (requires { renewed(child.base()); }) {
        renewed(child.base());
    } else if (child.valid()) {
        invalidated(child);
    }
}

/// `invalidate` of the part `part` of an output, a child of any form. One that is
/// not valid has no value to lose (END-4), but a growing list that lost every value
/// still has its size, which goes. A delta's `removed` leaves such a one alone
/// (TYPE-16h).
template <class O>
void cleared_child(const O& part) {
    if constexpr (staged_place<O>) {
        part.invalidate();
    } else if (fn_valid(part)) {
        invalidated(part);
    } else {
        renewed_child(part);
    }
}

/// Adds to `place` the positions that `path` names below an endpoint of the
/// schema `S` that is not there, a position past a growing list's end: its lists
/// that grow hold none, and an index outside a list fails as it does in one that
/// is there (EXPR-3, EXPR-7).
template <class S>
void place_vacant(std::span<const i64> path, std::vector<i64>& place, std::source_location where) {
    if constexpr (has_parts<S>) {
        if (!path.empty()) {
            parts<S>::vacant(path.front(), where, [&]<class Part>(i64 position, std::type_identity<Part>) {
                place.push_back(position);
                place_vacant<Part>(path.subspan(1), place, where);
            });
        }
    }
}

template <class E>
void invalidate_at(const E& endpoint, std::span<const i64> path, std::vector<i64>& place,
                   std::source_location where) {
    using S = schema_of<E>;
    if constexpr (has_parts<S>) {
        if (!path.empty()) {
            const bool held = fn_valid(endpoint);
            parts<S>::at(endpoint, path.front(), where, [&]<class Part>(i64 position, const Part& part) {
                place.push_back(position);
                if (part.present()) {
                    // END-11, END-5: a later clear or shrink must see the
                    // value before this invalidation, even several levels up.
                    // What an evaluation holds is settled when it ends.
                    if constexpr (list_schema<S>::value && !staged_place<E>) {
                        if constexpr (list_schema<S>::growing) {
                            remember_list_value(endpoint.base());
                        }
                        if constexpr (tracked_position<schema_of<Part>>) {
                            writing_position(endpoint.base(), static_cast<std::size_t>(position),
                                             PositionWrite::Invalidate);
                        }
                    }
                    invalidate_at(part.view(), path.subspan(1), place, where);
                } else {
                    place_vacant<schema_of<Part>>(path.subspan(1), place, where);
                }
            });
            if (held && !fn_valid(endpoint)) {
                parts<S>::emptied(endpoint);
            }
            return;
        }
    }
    cleared_child(endpoint);
}

/// A list's parts are its positions (`child`).
template <class C, auto N>
struct parts<hgraph::TSL<C, N>> {
    static constexpr bool by_position = true;

    template <class E, class F>
    static void at(const E& view, i64 index, std::source_location where, F act) {
        if constexpr (requires { view.written(std::size_t{}); }) {
            // What an evaluation holds of a list that grows is read by `child`, and
            // changed through the place that keeps the position's writes.
            const auto position = index < 0 ? list_position(index, view.size(), where)
                                            : static_cast<std::size_t>(index);
            act(static_cast<i64>(position), view.written(position));
        } else {
            const auto part = child(view, index, where);
            act(index < 0 ? static_cast<i64>(view.size()) + index : index, part);
        }
    }

    template <class F>
    static void vacant(i64 index, std::source_location where, F act) {
        using Shape = list_schema<hgraph::TSL<C, N>>;
        const bool counted = !Shape::growing || index < 0;
        act(counted ? static_cast<i64>(list_position(index, Shape::size, where)) : index, std::type_identity<C>{});
    }

    /// TYPE-16: a list whose every position lost its value keeps its positions.
    template <class E>
    static void emptied(const E&) {}
};

/// Gives the growing list `out` the size `size` (TYPE-16). hgraph keeps a
/// position that a smaller size drops until the cycle ends, and `resize_keeping`
/// gives the same child back where the list grows over it again.
template <class O>
void resized(const O& out, std::size_t size, RegrownSets sets = RegrownSets::Clear) {
    if constexpr (staged_place<O>) {
        // An evaluation that holds the list settles its size when it ends.
        out.resize(size);
    } else {
        const std::size_t held = out.size();
        // END-4, END-5: whole and delta writes also come here when the size
        // stays the same. Save validity before they change any positions.
        remember_list_value(out.base());
        withdraw_tail(out.base(), size);
        resize_keeping(out.base(), size, sets);
        for (std::size_t index = held; index < size; ++index) {
            revived(out.base().indexed_child_at(index));
            if constexpr (set_position<typename list_schema<schema_of<O>>::element>) {
                if (sets == RegrownSets::Net) {
                    continue;
                }
            }
            renewed_child(out[index]);
        }
    }
}

/// The position `index` of the list `out`, as the place that a write changes: what
/// an evaluation holds of a list that grows keeps a record of each one written.
template <class O>
auto changed_position(const O& out, std::size_t index) {
    if constexpr (requires { out.written(index); }) {
        return out.written(index);
    } else {
        return out[index];
    }
}

/// Record the position before descending into a composite write (END-5), and
/// before the first value of any other (CTRL-13.2).
template <class O>
auto written_position(const O& out, std::size_t index) {
    using C = typename list_schema<schema_of<O>>::element;
    if constexpr (staged_place<O>) {
        // What an evaluation holds is settled when it ends.
    } else if constexpr (tracked_position<C>) {
        writing_position(out.base(), index, PositionWrite::Supply);
    } else if (!out.base().indexed_child_at(index).valid()) {
        writing_position(out.base(), index, PositionWrite::Supply);
    }
    return changed_position(out, index);
}

/// TIME-7: makes `out`, a struct, a tuple or a fixed list with no part, valid
/// where it is not, which ticks. Given to a valid one it is no tick.
template <class O>
void give_empty(const O& out) {
    if (!out.valid()) {
        if constexpr (staged_place<O>) {
            out.hold_empty();
        } else {
            out.begin_mutation(out.evaluation_time()).mark_empty_delta();
        }
    }
}

/// Fails publication when a delta tries to resize a fixed list (TYPE-16).
/// TYPE-16e, ERR-18: position checks precede this failure.
[[noreturn]] void refused_delta(std::string message, std::source_location where);

/// TYPE-16e.3, TYPE-16f.3,7, END-3: fails where `delta` names a position outside a
/// fixed list of `size`, or moves its size. Updates must fit both the declared size
/// and the size after any reduction.
template <class D>
void check_fixed_delta(const D& delta, std::size_t size, std::source_location where) {
    const auto after = list_size_after(size, delta);
    const auto bound = std::min(size, after);
    for (const auto& [index, element] : delta.updated) {
        static_cast<void>(element);
        check_absolute_index(index, bound, where);
    }
    for (const i64 index : delta.removed) {
        check_absolute_index(index, size, where);
    }
    if (after != size) {
        refused_delta(std::format("a list of {} keeps its size, which the delta moves", size), where);
    }
}

/// The size that `delta` gives a list that grows and holds `held` positions. A
/// list whose every position lost its value keeps them, not valid (TYPE-16), and one
/// invalidated holds none (END-4). TYPE-16: positions are absolute, so one below
/// zero fails, and so does an update outside the size that the delta itself gives.
template <class D>
std::size_t growing_size_after(const D& delta, std::size_t held, std::source_location where) {
    for (const auto& [index, element] : delta.updated) {
        static_cast<void>(element);
        if (index < 0) {
            check_absolute_index(index, held, where);
        }
    }
    for (const i64 index : delta.removed) {
        if (index < 0) {
            check_absolute_index(index, held, where);
        }
    }
    const auto size = list_size_after(held, delta);
    if (delta.size_modified.has_value() && !delta.updated.empty() &&
        static_cast<std::uint64_t>(delta.updated.rbegin()->first) >= size) {
        fail(codes::index_out_of_range,
             std::format("the delta updates the position {} and gives the list a size of {}",
                         delta.updated.rbegin()->first, size),
             where);
    }
    return size;
}

/// A list's own positions, and then what each update names in its element.
template <class C, auto N>
struct delta_check<hgraph::TSL<C, N>> {
    template <class E, class D>
    static void of(const E& at, const D& delta, std::source_location where) {
        using Shape = list_schema<hgraph::TSL<C, N>>;
        constexpr bool none = std::is_same_v<E, not_held>;
        std::size_t held = Shape::size;
        if constexpr (Shape::growing) {
            if constexpr (!none) {
                held = at.size();
            }
            static_cast<void>(growing_size_after(delta, held, where));
        } else {
            check_fixed_delta(delta, held, where);
        }
        for (const auto& [index, element] : delta.updated) {
            if constexpr (!none && can_resize<C>) {
                if (static_cast<std::size_t>(index) < held) {
                    delta_check<C>::of(at[static_cast<std::size_t>(index)], element, where);
                    continue;
                }
            }
            delta_check<C>::of(not_held{}, element, where);
        }
    }
};

} // namespace detail

template <class C, auto N>
struct publisher<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using L = schema_value_t<hgraph::TSL<C, N>>;

    /// TIME-7: "A collection published whole is published as its change from
    /// what the result holds. Each ... position of a list that it gives is
    /// published, the same value again included, as an equal scalar is ... a
    /// position that it leaves out is removed. Where that leaves nothing to
    /// publish ... an empty list ... given to a valid empty one, the value is
    /// unchanged, and it is no tick. Where a `list<V>` ... is not valid, an
    /// empty one given whole makes it valid, and ticks": a growing list is
    /// given the size of the value, and each position its element.
    template <class O>
    static void whole(const O& out, const L& value, std::source_location where) {
        if constexpr (Shape::growing) {
            detail::resized(out, value.size(), detail::RegrownSets::Net);
        } else if constexpr (Shape::size == 0) {
            publish_empty(out);
        }
        for (std::size_t index = 0; index < value.size(); ++index) {
            publish_part(detail::written_position(out, index), value[index], where);
        }
    }

    /// TIME-7: "a `delta<T>` (TYPE-16), published as that change". TYPE-16:
    /// "A delta written with a smaller `size_modified` and no `removed`
    /// shrinks the list. A negative `size_modified` written reduces the list
    /// by that count ... a count more than the list holds leaves it empty,
    /// which is no failure. An `updated` entry written at the position after a
    /// `list<V>`'s last, with no `size_modified`, extends the list to hold it.
    /// One written further past it extends the list as well, and the positions
    /// between hold no value and are not valid ... A `list<V, N>` keeps its
    /// bounds: ... one in a delta made as the program runs fails the write
    /// that publishes it, as an index outside a list does (EXPR-3). An
    /// `updated` entry at or past the size that a `size_modified` written in
    /// the same delta gives contradicts it: ... the write that publishes it
    /// fails ... [A `removed` that names] a position of a list that holds no
    /// value, never set or already removed [is ignored]". A delta that names
    /// no change gives a growing list the size it has, which makes one that is
    /// not valid valid and empty, and ticks, and is no tick of a valid one
    /// (TIME-7). A fixed list with positions needs a child change to tick.
    /// A fixed list with no positions publishes an empty value instead.
    template <class O>
    static void change(const O& out, const typename endpoint_read<hgraph::TSL<C, N>>::delta_type& delta,
                       std::source_location where) {
        std::size_t size = 0;
        [[maybe_unused]] const std::size_t held = out.size();
        if constexpr (Shape::growing) {
            size = detail::growing_size_after(delta, held, where);
            detail::resized(out, size, detail::RegrownSets::Net);
            if constexpr (!detail::staged_place<O>) {
                // TYPE-16: a position grown over and given nothing is not valid,
                // whatever a dropped one held there, an empty value included. An
                // evaluation that holds the list forgets what a position held.
                for (std::size_t index = held; index < size; ++index) {
                    if (!delta.updated.contains(static_cast<i64>(index)) && out[index].valid()) {
                        detail::invalidated(out[index]);
                    }
                }
            }
        } else {
            size = Shape::size;
            detail::check_fixed_delta(delta, size, where);
            if constexpr (Shape::size == 0) {
                publish_empty(out);
            }
        }
        for (const i64 index : delta.removed) {
            if (static_cast<std::uint64_t>(index) < size) {
                // An invalid position keeps what it holds, including a growing list's size (TYPE-16h.6).
                if (!fn_valid(out[static_cast<std::size_t>(index)])) {
                    continue;
                }
                const auto part = detail::changed_position(out, static_cast<std::size_t>(index));
                if constexpr (detail::tracked_position<C> && !detail::staged_place<O>) {
                    if (detail::removing_position(out.base(), static_cast<std::size_t>(index))) {
                        continue;
                    }
                }
                detail::invalidated(part);
            }
        }
        for (const auto& [index, element] : delta.updated) {
            if constexpr (Shape::growing && detail::set_position<C> && !detail::staged_place<O>) {
                // TIME-7: the position is a new one, which holds what the delta adds.
                // A dropped set can still have its members, so END-5 takes the
                // net change from them. An evaluation that holds the list nets its own.
                if (static_cast<std::size_t>(index) >= held) {
                    publish_part(detail::written_position(out, static_cast<std::size_t>(index)), element.added,
                                 where);
                    continue;
                }
            }
            change_part(detail::written_position(out, static_cast<std::size_t>(index)), element, where);
        }
    }

  private:
    // TIME-7: a fixed list of size zero has no child to tick it. A whole
    // value or a checked delta makes it valid once, also after invalidation.
    template <class O>
    static void publish_empty(const O& out) {
        detail::give_empty(out);
    }

    // A position that an evaluation holds publishes into the evaluation.
    template <class P, class V>
    static void publish_part(const P& part, const V& value, std::source_location where) {
        detail::publisher_of<P, C>::type::whole(part, value, where);
    }
    template <class P, class D>
    static void change_part(const P& part, const D& delta, std::source_location where) {
        detail::publisher_of<P, C>::type::change(part, delta, where);
    }
};

/// `out[index]` as the place that an assignment writes, or that holds the one
/// it writes (TIME-7, GEN-20). A negative index counts from the end (EXPR-7).
/// One at or past the end of a list that grows extends it, as the delta that
/// sets the position does, and leaves the positions between not valid
/// (TYPE-16). Any other index outside the list fails with
/// `value.index_out_of_range` (EXPR-3). A list that grows and whose writes an
/// evaluation holds has its own (part_writes.h).
template <class O>
auto out_position(const O& out, i64 index, std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<schema_of<O>>;
    if constexpr (Shape::growing) {
        const std::size_t held = out.size();
        if (index >= 0 && static_cast<std::uint64_t>(index) >= held) {
            const auto position = static_cast<std::size_t>(index);
            detail::resized(out, position + 1);
            for (std::size_t added = held; added <= position; ++added) {
                if (out[added].valid()) {
                    detail::invalidated(out[added]);
                }
            }
            return detail::written_position(out, position);
        }
    }
    const auto position = detail::list_position(index, out.size(), where);
    if constexpr (Shape::growing) {
        // END-4: an in-place write can precede a clear in this evaluation.
        detail::remember_list_value(out.base());
    }
    return detail::written_position(out, position);
}

/// A list's delta gives a list that is not valid a value where it leaves the
/// list with no position, valid and empty, or gives a position one. One that
/// leaves positions and a value in none of them does not (TIME-7). The size it
/// leaves follows from the one the list has, which an earlier write of the
/// evaluation may have moved (TYPE-16e). One that names a position outside the
/// list gives nothing: its publication fails (TYPE-16f).
template <class C, auto N>
struct gives_value<hgraph::TSL<C, N>> {
    template <class E, class V>
    static bool of(const E& endpoint, const V& value) {
        using Shape = detail::list_schema<hgraph::TSL<C, N>>;
        if constexpr (std::is_same_v<V, typename endpoint_read<hgraph::TSL<C, N>>::delta_type>) {
            constexpr bool held = !std::is_same_v<E, not_held>;
            std::size_t size = 0;
            if constexpr (held) {
                size = endpoint.size();
            }
            std::size_t left = 0;
            if constexpr (Shape::growing) {
                left = detail::list_size_after(size, value);
            } else {
                left = Shape::size;
            }
            if (!value.updated.empty() &&
                (value.updated.begin()->first < 0 ||
                 static_cast<std::uint64_t>(value.updated.rbegin()->first) >= left)) {
                return false;
            }
            for (const auto& [index, element] : value.updated) {
                if constexpr (held) {
                    if (static_cast<std::size_t>(index) < size) {
                        if (gives_value<C>::of(endpoint[static_cast<std::size_t>(index)], element)) {
                            return true;
                        }
                        continue;
                    }
                }
                if (gives_value<C>::of(not_held{}, element)) {
                    return true;
                }
            }
            return left == 0;
        } else {
            return true;
        }
    }

    /// Whether `value` gives the part of the list at `place` a value
    /// (`detail::supplies`): a delta an entry for its position, and a whole
    /// value an element there.
    template <class E, class V>
    static bool part(const E& endpoint, const V& value, std::span<const i64> place) {
        const i64 position = place.front();
        const auto given = [&](const auto& element) {
            if constexpr (!std::is_same_v<E, not_held>) {
                if (position >= 0 && static_cast<std::size_t>(position) < endpoint.size()) {
                    return detail::supplies<C>(endpoint[static_cast<std::size_t>(position)], element,
                                               place.subspan(1));
                }
            }
            return detail::supplies<C>(not_held{}, element, place.subspan(1));
        };
        if constexpr (std::is_same_v<V, typename endpoint_read<hgraph::TSL<C, N>>::delta_type>) {
            const auto entry = value.updated.find(position);
            return entry != value.updated.end() && given(entry->second);
        } else {
            return position >= 0 && static_cast<std::size_t>(position) < value.size() &&
                   given(static_cast<const typename V::value_type&>(value[static_cast<std::size_t>(position)]));
        }
    }
};

// ---- Wiring a child (TIME-1, TIME-9) ---------------------------------------

/// The name of the node `FixedElement`, by which a capture knows it, as
/// `selected_element_name`.
inline constexpr auto fixed_element_name = "hgl.list_element";

/// The node that designates the element of a fixed list that a live index
/// selects, for a connection of it in a graph (`element_port` of a port):
/// its result is a reference to the position the index names, published
/// again only where that changes, so that a reader of it moves to another
/// child as the index ticks, and is not valid where the index is not
/// (TIME-10, TIME-1: "A child of a collection ... is an endpoint whether
/// or not it is valid"). A fixed list has every position it will have: an
/// index below zero counts from the end, and one outside the list fails the
/// read in that cycle with `value.index_out_of_range` (EXPR-3, EXPR-7). The
/// index's input validity is unchecked and read as the evaluation itself
/// has it, so that a tick to an index that is not valid publishes the
/// empty designation, which hgraph's own scheduling of a checked input
/// would not.
template <class C, auto N>
struct FixedElement {
    static constexpr auto name = fixed_element_name;
    // TIME-10: publish the first designation even if neither input ticks at graph start.
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"values", hgraph::TSL<C, N>, hgraph::InputValidity::Unchecked> values,
                     hgraph::In<"index", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> index,
                     hgraph::Scalar<"site", Caller> site, hgraph::Out<hgraph::REF<C>> out) {
        hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
        if (index.valid()) {
            const auto position = detail::list_position(index.value(), static_cast<std::size_t>(N),
                                                        site.value().where);
            const hgraph::TSLInputView& list = values;
            reference = list.at(position).reference();
        }
        if (out.valid() && out.value().template checked_as<hgraph::TimeSeriesReference>() == reference) {
            return;
        }
        out.set(reference);
    }
};

namespace detail {
/// IDX-6: an absent position of a growing list has no value. Only
/// writes and fixed list reads diagnose an offset before the beginning.
inline std::optional<i64> read_index(std::optional<i64> index, std::size_t count) {
    if (!index) {
        return std::nullopt;
    }
    return position_in(*index, count);
}

/// IDX-7: resolve against the original, never the extension we published.
std::optional<i64> write_index(std::optional<i64> index, std::size_t count, Caller site);

/// TIME-9a.1: select the same producer for concrete fields as the
/// ordinary bracket reader or writer selects for the declared ones.
template <class S, class Key, bool Write = false>
struct SelectsPart {
    using K = schema_value_t<Key>;
    static constexpr auto name = "hgl.selects_part";

    static void eval(hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key,
                     hgraph::Scalar<"position", configured<K>> position, hgraph::Scalar<"site", Caller> site,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        auto current = whole<Key>::read(key);
        if constexpr (list_schema<S>::value) {
            if constexpr (!list_schema<S>::growing) {
                if (current) {
                    current = static_cast<i64>(list_position(*current, list_schema<S>::size, site.value().where));
                }
            } else {
                const auto size = original.base().data_view().indexed_child_count();
                current = Write ? write_index(current, size, site.value()) : read_index(current, size);
            }
        }
        const bool here = current && *current == position.value().held;
        if (!out.valid() || out.value().template checked_as<hgraph::Bool>() != here) {
            out.set(here);
        }
    }
};

/// Select a concrete source with the same per-field switch as a moving
/// write. Later member replacements can then reuse replaced_given_child.
template <class S, class Key>
void select_part(const hgraph::Port<S>& parent, const hgraph::Port<Key>& key, const schema_value_t<Key>& name,
                 const GivenSource& source, std::optional<GivenSource>& selected, Caller site = {}) {
    auto& wiring = parent.checked_wiring();
    const auto here = ::hglrt::shared_node<SelectsPart<S, Key>>(wiring, parent, key,
                                                                configured<schema_value_t<Key>>{name}, site);
    const auto choice = key_ticks::watch_choice<part_schema_t<S>>(
        wiring, {here.erased(), std::nullopt}, selected ? &selected->source : nullptr, &source.source);
    selected = choose_given(wiring, hgraph::schema_descriptor<part_schema_t<S>>::ts_meta(), choice, selected, source);
}

/// TIME-9a.1: a fixed write can name a sparse position. A moving write
/// can contribute concrete fields even where the key is new.
template <class S, class K>
std::optional<hgraph::Port<part_schema_t<S>>> given_at(const hgraph::Port<S>& whole, const K& key) {
    if (whole.parts() != nullptr) {
        if (auto given = given_at_key(whole.checked_wiring(), whole.facts(), hgraph::Value{key}.view())) {
            return given_port<part_schema_t<S>>(whole.wiring(), std::move(*given));
        }
    }
    return std::nullopt;
}

/// The connection given for the position `at` of `values`, where the graph knows
/// more of it than the list declares.
template <class C, auto N>
std::optional<hgraph::Port<C>> given_position(const hgraph::Port<hgraph::TSL<C, N>>& values, std::size_t at) {
    if constexpr (list_schema<hgraph::TSL<C, N>>::growing) {
        return given_at(values, static_cast<i64>(at));
    } else {
        const auto* declared = hgraph::schema_descriptor<hgraph::TSL<C, N>>::ts_meta();
        if (values.facts() != nullptr || is_given(values.own(), declared)) {
            return hgraph::Port<C>{values.wiring(), given_child(values.given(), at, declared)};
        }
    }
    return std::nullopt;
}
} // namespace detail

/// TIME-1, TIME-9: hgraph follows the child at the checked absolute
/// position, including a growing position that is absent at bind time.
/// EXPR-7: fixed lists resolve negative indices here. Relative indices
/// of growing lists use `select_element` against the current length.
template <class C, auto N>
hgraph::Port<C> element_port(const hgraph::Port<hgraph::TSL<C, N>>& values, i64 index,
                             std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    if constexpr (Shape::growing) {
        if (index < 0) {
            detail::check_absolute_index(index, 0, where);
        }
    }
    const auto position = Shape::growing ? static_cast<std::size_t>(index)
                                         : detail::list_position(index, Shape::size, where);
    if constexpr (detail::holds_abstract<hgraph::TSL<C, N>>) {
        // TIME-9a.1: a position has the struct it was given.
        if (auto given = detail::given_position(values, position)) {
            return std::move(*given);
        }
        if (values.stands_for_none()) {
            auto element = hgraph::tsl_element(values, position);
            element.set_facts({.none = true});
            return element;
        }
    }
    return hgraph::tsl_element(values, position);
}

/// The connection of the element of a fixed temporal list `values` that the
/// live `index` selects, `items[idx]` (EXPR-7: "Structural projection
/// selects a child connection", "Brackets read an element of a list ... by
/// an `i64` index"): a node of its own (`FixedElement`) designates it,
/// whatever the list's source, as a reader bound to a fixed position cannot
/// follow an index that moves. Its result is the child's connection, which
/// a reader observes and follows as the index ticks (TIME-10). Reads of one
/// list at one index share the node, also in a child graph that is given the
/// list twice (FN-3).
template <class C, auto N>
    requires(!detail::list_schema<hgraph::TSL<C, N>>::growing)
hgraph::Port<C> element_port(const hgraph::Port<hgraph::TSL<C, N>>& values,
                             const hgraph::Port<hgraph::TS<i64>>& index,
                             std::source_location where = std::source_location::current()) {
    const auto designated =
        ::hglrt::shared_node<FixedElement<C, N>>(values.checked_wiring(), values, index, Caller{where});
    auto element = designated.template as<C>();
    if constexpr (detail::holds_abstract<C>) {
        detail::SelectedStruct selected{hgraph::schema_descriptor<C>::ts_meta()};
        std::vector<GivenSource> parts;
        for (std::size_t at = 0; at < static_cast<std::size_t>(N); ++at) {
            parts.push_back(element_port(values, static_cast<i64>(at)).given());
            selected.take(parts.back());
        }
        // TIME-9a.1: a concrete element can have abstract children.
        // Join those fields separately, as for a growing list.
        if (!detail::plain_abstract<C> || selected.common()) {
            std::optional<GivenSource> source;
            for (std::size_t at = 0; at < parts.size(); ++at) {
                detail::select_part(values, index, static_cast<i64>(at), parts[at], source, Caller{where});
            }
            if (source) {
                element.set_selected(std::move(*source));
            }
        } else {
            element.set_facts({.none = selected.none()});
        }
    }
    return element;
}

} // namespace hglrt
