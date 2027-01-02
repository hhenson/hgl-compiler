// Traces (TST-4 to TST-7, TST-16, CEVAL-2, CEVAL-4): an eval's recording and
// a trace written out, dense or timed; whether two are the same, and where
// they first differ; what one written out replays to an input and gives a
// `const fn`.
//
// A cell is one cycle's publication (TST-5), "written as a `return` is
// (TIME-7) ... a T, published whole, or a `delta<T>`". Where a T publishes
// whole, as a scalar and a nullable scalar do, "the two are one", and a
// cell is a T (a nullable's `std::optional`, where a published null is an
// optional that holds nothing, and its delta the `nullable_delta` that
// holds the same). Where T's delta is a value of another type,
// a tuple's or a list's (values.h), a cell is either, `Cell<T>`: a
// `delta_t<T>`, "compared with the delta its cycle published", or a
// `Whole<T>`, compared "with the value the result holds once its cycle has
// published". An eval's recording holds each publication's delta, as core's
// `record` keeps it; the value the result held is kept beside it where the
// eval's entry gives it (testing.h, `hold`).
#pragma once

#include <hglrt/any.h>
#include <hglrt/failure.h>
#include <hglrt/scalar.h>
#include <hglrt/temporal.h>
#include <hglrt/tenors.h>
#include <hglrt/tolerance.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <algorithm>
#include <cstddef>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace hglrt {
// Declared in collections.h, which a trace of a dictionary includes; a
// trace's writer of one (`Writer`) names them alone.
template <class K, class V>
struct dict;
template <class K, class V, class D>
struct dict_delta;
// Declared in collections.h: the members of a struct the compiler writes,
// by which a mismatch reads a struct's delta (`arrival_text`).
template <class S>
struct fields;
namespace detail {
/// Whether `property`, a delta of a value of `F`, sets a part of it, at any depth
/// (structs.h).
template <class F, class P>
bool sets_part(const P& property);
} // namespace detail
} // namespace hglrt

namespace hglrt::testing {

using hglrt::text_of;

/// The smallest step of time (CRUN-3): a microsecond, hgraph's `MIN_TD`.
duration smallest_step() noexcept;

/// The earliest start (CRUN-3): "one smallest step after
/// `1970-01-01T00:00:00Z`", hgraph's `MIN_ST`, which a simulation of hgraph
/// runs from.
datetime earliest_start() noexcept;

/// The latest end (CRUN-3): "one smallest step before `forever`", which is
/// `2262-04-11T00:00:00Z`. A run's end is no later than it.
datetime latest_end() noexcept;

// ---- Cells (TST-5) -------------------------------------------------------

/// A cell written as a whole value of T, where T's delta is no T.
template <class T>
struct Whole {
    T value;
};

namespace detail {
/// Whether a T publishes whole (`publishes_whole`).
template <class T>
constexpr bool published_whole() {
    if constexpr (hglrt::detail::is_optional<T>::value) {
        using P = typename T::value_type;
        return std::is_same_v<delta_t<P>, P>;
    } else {
        return std::is_same_v<delta_t<T>, T>;
    }
}
} // namespace detail

/// Whether a T publishes whole: its delta is a T, or, of a nullable whose
/// payload's delta is the payload, the `nullable_delta` that holds the
/// same as the nullable.
template <class T>
inline constexpr bool publishes_whole = detail::published_whole<T>();

/// A cell of a trace of a T: a T where a T publishes whole, and otherwise a
/// delta of it or a whole value.
template <class T, class D = delta_t<T>>
using Cell = std::conditional_t<publishes_whole<T>, T, std::variant<D, Whole<T>>>;

// ---- Traces (TST-6, TST-7, CEVAL-4) --------------------------------------

/// A trace of a T written out dense, `[7, _, 9]` (TST-6): cell i is the
/// publication i smallest steps after the run's start, and an empty cell,
/// `_`, is none.
template <class T, class D = delta_t<T>>
using Dense = std::vector<std::optional<Cell<T, D>>>;

/// The key of a timed trace's entry (TST-7): a duration from the run's start,
/// or an instant.
using TraceKey = std::variant<duration, datetime>;

/// A trace of a T written out timed, `[0s: 7, 2s: 9]` (TST-7): its
/// publications in the order written, each with its key.
template <class T, class D = delta_t<T>>
struct Timed {
    std::vector<std::pair<TraceKey, Cell<T, D>>> entries;
};

/// Publications as core's `record` keeps them, and as `replay` takes its
/// items (CEVAL-2, CEVAL-4, TST-16): each one's instant and what it
/// published, in time order. A `Recorded<delta_t<T>>` is what a `const fn`
/// is given for a trace of a T.
template <class T>
using Recorded = list<std::tuple<datetime, T>>;

/// The value a result held once each of its publications was made, by the
/// instant of each: none where it held no whole value, a part of it not
/// valid.
template <class T>
using Held = list<std::tuple<datetime, std::optional<T>>>;

/// The trace of an eval of a target whose result is a T (CEVAL-4): the
/// instant its run started at, which its publications are read against;
/// what its run recorded; and, where its entry gave them, the values the
/// result held. D is the HGL delta type (TST-16). The held C++ type
/// alone loses the distinction between a window and a list (TYPE-11).
template <class T, class D = delta_t<T>>
struct Recording {
    datetime start{};
    Recorded<D> entries{};
    std::optional<Held<T>> held{};
};

/// CTRL-10, TST-4: keep the selected recording's start, publications and
/// held values even when another branch has a different held type.
template <class... Recordings>
struct TraceChoice {
    std::variant<Recordings...> recording;

    TraceChoice() = default;

    template <class Source>
        requires std::is_constructible_v<std::variant<Recordings...>, Source>
    TraceChoice(Source&& source) : recording(std::forward<Source>(source)) {}

    template <class... Sources>
    TraceChoice(const TraceChoice<Sources...>& source)
        : recording(std::visit(
              [](const auto& selected) -> std::variant<Recordings...> { return selected; },
              source.recording)) {}
};

namespace detail {
/// The held value and delta of a `Cell<T, D>`.
template <class C>
struct value_of_cell {
    using type = C;
    using delta = delta_t<C>;
};
template <class D, class T>
struct value_of_cell<std::variant<D, Whole<T>>> {
    using type = T;
    using delta = D;
};
} // namespace detail

// ---- Comparison (TST-4) ----------------------------------------------------

/// A comparison with neither option: "data compare exactly", by the language's
/// equality (OPS-2).
struct Exactly {
    void check() const {}
    template <class T>
    bool same(const T& left, const T& right) {
        return eq__T_T(left, right);
    }
    [[nodiscard]] std::string said() const { return {}; }
};

/// A comparison with `abs` or `rel`: each pair of numbers in the data is
/// compared with them (NUM-4), and all else exactly.
class Tolerantly {
  public:
    Tolerantly(f64 abs, f64 rel, std::source_location where) : within_(abs, rel, where) {}
    void check() const { within_.check(); }
    template <class T>
    bool same(const T& left, const T& right) {
        return hglrt::detail::close_to(left, right, within_);
    }
    [[nodiscard]] std::string said() const { return within_.said(); }

  private:
    hglrt::detail::Tolerance within_;
};

/// The options of `left =={abs: abs, rel: rel} right` of two traces, each zero
/// where it is left out. The comparison checks them, after both operands are
/// evaluated.
inline Tolerantly tolerance(f64 abs, f64 rel,
                            std::source_location where = std::source_location::current()) {
    return {abs, rel, where};
}

namespace detail {
/// Fails a timed trace whose keys do not strictly increase (TST-7). The
/// catalogue's `trace.key_order` is a source rejection; a key known only as
/// the program runs fails with no code.
[[noreturn]] void unordered_keys();

/// Fails a trace that would publish before its run's start (CEVAL-2).
[[noreturn]] void before_start();

/// Fails the comparison of a cell written whole with a recording that
/// holds no value of the result: an entry that gave none is an internal
/// fault of the generated code, and no HGL failure.
[[noreturn]] void nothing_held();

/// Fails the replay of a window written whole (TYPE-11): its delta is
/// the value that arrived, and a whole one names none. The analyser
/// refuses a window's samples written whole, so one here is an internal
/// fault of the generated code, and no HGL failure. An empty collection
/// written whole holds no window and replays (`Writer`).
[[noreturn]] void window_written_whole();

/// The key `key` of a timed trace read against a run that started at
/// `start`, where there is one: a duration from the start.
TraceKey relative_key(const TraceKey& key, const std::optional<datetime>& start);

/// Whether `earlier` is before `later`; fails where the two cannot be
/// ordered, a duration and an instant read against no run.
bool before(const TraceKey& earlier, const TraceKey& later);

/// The text of a key: a duration from the run's start, or an instant.
std::string key_text(const TraceKey& key);

/// One publication of a trace of a T, as two are compared: its key, and the
/// cell written for it, or, in a recording, the delta it published and the
/// value the result then held, where the run gave it.
template <class T, class D = delta_t<T>>
struct Seen {
    TraceKey key;
    const Cell<T, D>* written = nullptr;
    const D* published = nullptr;
    /// Whether the run gave the values its result held.
    bool holding = false;
    /// The value the result held, where it was given one for this instant;
    /// none within where it held no whole value.
    const std::optional<T>* held = nullptr;
};

template <class C>
using seen_cell = Seen<typename value_of_cell<C>::type, typename value_of_cell<C>::delta>;

/// A trace as its publications, each with its key: a duration from the
/// run's start where there is one to read it against. A dense trace's empty
/// cells are no publication.
template <class C>
std::vector<seen_cell<C>> relative(const std::vector<std::optional<C>>& trace,
                                   const std::optional<datetime>&) {
    std::vector<seen_cell<C>> out;
    for (std::size_t position = 0; position < trace.size(); ++position) {
        if (trace[position].has_value()) {
            out.push_back(
                {.key = smallest_step() * static_cast<i64>(position), .written = &*trace[position]});
        }
    }
    return out;
}

template <class T, class D>
std::vector<Seen<T, D>> relative(const Timed<T, D>& trace, const std::optional<datetime>& start) {
    std::vector<Seen<T, D>> out;
    for (const auto& [key, cell] : trace.entries) {
        TraceKey after = relative_key(key, start);
        if (!out.empty() && !before(out.back().key, after)) {
            unordered_keys();
        }
        out.push_back({.key = std::move(after), .written = &cell});
    }
    return out;
}

template <class T, class D>
std::vector<Seen<T, D>> relative(const Recording<T, D>& trace, const std::optional<datetime>& start) {
    std::vector<Seen<T, D>> out;
    // The values held are in time order, as the publications are: each is
    // found walking the two together.
    std::size_t next_held = 0;
    for (const auto& [at, published] : trace.entries) {
        Seen<T, D> seen{.key = relative_key(at, start),
                        .published = &published,
                        .holding = trace.held.has_value()};
        if (trace.held.has_value()) {
            const Held<T>& held = *trace.held;
            while (next_held < held.size() && std::get<0>(held[next_held]) < at) {
                ++next_held;
            }
            if (next_held < held.size() && std::get<0>(held[next_held]) == at) {
                seen.held = &std::get<1>(held[next_held]);
            }
        }
        out.push_back(seen);
    }
    return out;
}

template <class T, class D>
std::optional<datetime> start_of(const Recording<T, D>& trace) {
    return trace.start;
}
template <class Trace>
std::optional<datetime> start_of(const Trace&) {
    return std::nullopt;
}

/// The T a trace is of.
template <class Trace>
struct trace_of;
template <class C>
struct trace_of<std::vector<std::optional<C>>> {
    using type = typename value_of_cell<C>::type;
    using delta = typename value_of_cell<C>::delta;
};
template <class T, class D>
struct trace_of<Timed<T, D>> {
    using type = T;
    using delta = D;
};
template <class T, class D>
struct trace_of<Recording<T, D>> {
    using type = T;
    using delta = D;
};

/// What names a trace in a failure.
template <class Trace>
std::string name_of(const Trace&) {
    return "the trace written out";
}
template <class T, class D>
std::string name_of(const Recording<T, D>&) {
    return "the eval";
}

/// Whether two cells written out are the same: a whole value as a whole
/// value, and a delta as a delta.
template <class T, class D, class Within>
bool same_written(const Cell<T, D>& left, const Cell<T, D>& right, Within& within) {
    if constexpr (publishes_whole<T>) {
        return within.same(left, right);
    } else {
        if (left.index() != right.index()) {
            return false;
        }
        if (left.index() == 0) {
            return within.same(std::get<0>(left), std::get<0>(right));
        }
        return within.same(std::get<1>(left).value, std::get<1>(right).value);
    }
}

/// Whether a written cell asks for the selected recording's publication
/// or for a whole value of the recording's held type (TST-5). `WrittenFirst`
/// says which of the two is the left operand, which a message names first.
template <bool WrittenFirst, class T, class U, class D, class Within>
bool matches(const Cell<T, D>& cell, const Seen<U, D>& seen, Within& within) {
    const auto same = [&]<class V>(const V& written, const V& recorded) {
        return WrittenFirst ? within.same(written, recorded) : within.same(recorded, written);
    };
    if constexpr (publishes_whole<T>) {
        return same.template operator()<D>(hglrt::detail::published_value<D>(cell), *seen.published);
    } else {
        if (cell.index() == 0) {
            return same.template operator()<D>(std::get<0>(cell), *seen.published);
        }
        if constexpr (std::is_same_v<T, U>) {
            if (!seen.holding) {
                nothing_held();
            }
            return seen.held != nullptr && seen.held->has_value() &&
                   same.template operator()<T>(std::get<1>(cell).value, **seen.held);
        }
        return false;
    }
}

/// TST-4, TST-16: recordings compare published deltas even when their
/// held types differ. Only a written expectation can ask for a whole value.
template <class Left, class Right, class T, class U, class D, class Within>
bool same_cell(const Seen<T, D>& left, const Seen<U, D>& right, Within& within) {
    constexpr bool left_recorded = std::is_same_v<Left, Recording<T, D>>;
    constexpr bool right_recorded = std::is_same_v<Right, Recording<U, D>>;
    if constexpr (left_recorded && right_recorded) {
        return within.same(*left.published, *right.published);
    } else if constexpr (left_recorded) {
        return matches<false, U>(*right.written, left, within);
    } else if constexpr (right_recorded) {
        return matches<true, T>(*left.written, right, within);
    } else {
        static_assert(std::is_same_v<T, U>, "two written traces must match the held type");
        return same_written<T, D>(*left.written, *right.written, within);
    }
}

// ---- The text of a publication holding a window (TST-4, TYPE-11) --------
//
// A window holds `list<W>` while its delta is the `W` that arrived, so the
// C++ type of a composite holding one loses the window: the name of its
// delta (values.h, `member_name`) names the held list, `delta<list<list<i64>>>`
// for a `delta<list<rolling_window<i64, 3, 2>>>`, the name of a list of
// lists' delta too. A mismatch names such a delta with each window
// position as a window, `delta<list<rolling_window<i64, ...>>>`, its bounds,
// which the runtime does not hold, left out; a value held keeps its own text.

/// Whether `dict_delta` is the delta of a dictionary.
template <class D>
struct is_dict_delta : std::false_type {};
template <class K, class V, class D>
struct is_dict_delta<dict_delta<K, V, D>> : std::true_type {};

/// The type of the member a member pointer `P`, `M S::*`, names.
template <class P>
struct member_of;
template <class M, class S>
struct member_of<M S::*> {
    using type = M;
};

/// The members of struct `S`, as `fields<S>` lists them.
template <class S>
using members_t = std::remove_cvref_t<decltype(hglrt::fields<S>::members)>;

/// How many fields struct `S` has.
template <class S>
inline constexpr std::size_t field_count = std::tuple_size_v<members_t<S>>;

/// The type of struct `S`'s field `I`.
template <class S, std::size_t I>
using field_t = typename member_of<std::tuple_element_t<I, members_t<S>>>::type;

/// Whether `D` is the delta of the struct `V`, both written by the
/// compiler with their fields and names (collections.h, `fields`; values.h,
/// `type_named`): each of `D`'s fields the optional of the delta of `V`'s.
template <class V, class D>
constexpr bool struct_delta() {
    if constexpr (std::is_same_v<V, D>) {
        return false;
    } else if constexpr (requires {
                             hglrt::fields<V>::members;
                             hglrt::fields<D>::members;
                             hglrt::type_named<D>::fields;
                             hglrt::type_named<D>::delta;
                         }) {
        return hglrt::type_named<D>::delta && field_count<V> == field_count<D>;
    } else {
        return false;
    }
}

/// Whether a position holding a `V` whose delta is `D` is a window: the
/// list it holds, and the `W` (or, of a nullable W, `delta<atomic<W?>>`)
/// that arrives (TYPE-11).
template <class V, class D>
inline constexpr bool window_position =
    std::is_same_v<V, list<D>> || hglrt::detail::is_nullable_window<V, D>::value;

/// Whether a `D`, the delta of a `V`, is or holds a window position.
template <class V, class D>
constexpr bool holds_window() {
    if constexpr (std::is_same_v<V, D>) {
        // A position that is its own delta, an atomic or a delta held as a
        // value (TYPE-16b), publishes whole: it names no arrival, and keeps
        // its own name, `delta<...>` included.
        return false;
    } else if constexpr (window_position<V, D>) {
        return true;
    } else if constexpr (hglrt::detail::is_list_delta<D>::value) {
        return holds_window<typename D::list_type::value_type, typename D::member_delta>();
    } else if constexpr (is_dict_delta<D>::value) {
        return holds_window<typename D::dict_type::mapped_type, typename D::member_delta>();
    } else if constexpr (hglrt::detail::is_nullable_delta<D>::value) {
        return holds_window<typename D::payload_type, typename D::delta_type>();
    } else if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
        return []<class... W, class... E>(std::type_identity<tuple_delta<std::tuple<W...>, E...>>) {
            return (holds_window<W, E>() || ...);
        }(std::type_identity<D>{});
    } else if constexpr (struct_delta<V, D>()) {
        // A struct's delta holds an optional of each field's.
        return []<std::size_t... I>(std::index_sequence<I...>) {
            return (holds_window<field_t<V, I>, typename field_t<D, I>::value_type>() || ...);
        }(std::make_index_sequence<field_count<V>>{});
    } else {
        return false;
    }
}

template <class V, class D>
std::string arrival_name();

/// The name of a position holding a `V` whose delta is `D`: a window as
/// one, and otherwise as `member_name` has it.
template <class V, class D>
std::string position_name() {
    if constexpr (!holds_window<V, D>()) {
        return hglrt::detail::member_name<V, D>();
    } else if constexpr (window_position<V, D>) {
        return "rolling_window<" + type_name<typename V::value_type>() + ", ...>";
    } else if constexpr (struct_delta<V, D>()) {
        // A struct is named by its own name, which holds no window's.
        return hglrt::detail::member_name<V, D>();
    } else {
        // `delta<X>`, of which this is the X.
        const std::string delta = arrival_name<V, D>();
        return delta.substr(6, delta.size() - 7);
    }
}

/// The name of a list's, a dictionary's, a tuple's or a nullable's delta `D`
/// that holds a window position.
template <class V, class D>
std::string arrival_name() {
    if constexpr (hglrt::detail::is_list_delta<D>::value) {
        using L = typename D::list_type;
        const std::string element = position_name<typename L::value_type, typename D::member_delta>();
        if constexpr (hglrt::detail::is_fixed_list<L>::value) {
            return "delta<list<" + element + ", " + std::to_string(std::tuple_size_v<L>) + ">>";
        } else {
            return "delta<list<" + element + ">>";
        }
    } else if constexpr (is_dict_delta<D>::value) {
        using M = typename D::dict_type;
        return "delta<dict<" + type_name<typename M::key_type>() + ", " +
               position_name<typename M::mapped_type, typename D::member_delta>() + ">>";
    } else if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
        return []<class... W, class... E>(std::type_identity<tuple_delta<std::tuple<W...>, E...>>) {
            std::string parts;
            ((parts += (parts.empty() ? "" : ", ") + position_name<W, E>()), ...);
            return "delta<tuple<" + parts + ">>";
        }(std::type_identity<D>{});
    } else {
        static_assert(hglrt::detail::is_nullable_delta<D>::value);
        return "delta<" + position_name<typename D::payload_type, typename D::delta_type>() + "?>";
    }
}

/// The text of `delta`, the delta of a `V`, as `text_of` writes it, but
/// for the name of each delta that holds a window position (above).
template <class V, class D>
std::string arrival_text(const D& delta) {
    if constexpr (!holds_window<V, D>() || window_position<V, D>) {
        return text_of(delta);
    } else if constexpr (hglrt::detail::is_list_delta<D>::value) {
        using E = typename D::list_type::value_type;
        return hglrt::detail::list_delta_text(arrival_name<V, D>(), delta, [](const auto& change) {
            return arrival_text<E, typename D::member_delta>(change);
        });
    } else if constexpr (is_dict_delta<D>::value) {
        using W = typename D::dict_type::mapped_type;
        std::vector<std::string> updated;
        for (const auto& [key, change] : delta.updated) {
            updated.push_back(text_of(key) + ": " + arrival_text<W, typename D::member_delta>(change));
        }
        std::vector<std::string> removed;
        for (const auto& key : delta.removed) {
            removed.push_back(text_of(key));
        }
        // In the order of their text, as a dictionary's are written.
        std::ranges::sort(updated);
        std::ranges::sort(removed);
        return hglrt::detail::delta_literal(arrival_name<V, D>(),
                                            {{"updated", hglrt::detail::dict_literal(updated)},
                                             {"removed", hglrt::detail::set_literal(removed)}});
    } else if constexpr (struct_delta<V, D>()) {
        // As the struct's delta is written (collections.h, `value_form`):
        // each field that changed, by name.
        std::string parts;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    const auto& field = delta.*std::get<I>(hglrt::fields<D>::members);
                    if (field.has_value()) {
                        parts += (parts.empty() ? "" : ", ") +
                                 std::string{hglrt::type_named<D>::fields[I]} + ": " +
                                 arrival_text<field_t<V, I>, typename field_t<D, I>::value_type>(*field);
                    }
                }(),
                ...);
        }(std::make_index_sequence<field_count<D>>{});
        if (!delta.removed_.empty()) {
            parts += (parts.empty() ? "" : ", ") + std::string{"removed: "} + text_of(delta.removed_);
        }
        return type_name<D>() + "(" + parts + ")";
    } else if constexpr (hglrt::detail::is_nullable_delta<D>::value) {
        return arrival_name<V, D>() + "(" +
               (delta.value.has_value()
                    ? "value: " + arrival_text<typename D::payload_type, typename D::delta_type>(*delta.value)
                    : "") +
               ")";
    } else {
        // A tuple's: each position's delta, or null.
        const std::string updated = [&]<std::size_t... I>(std::index_sequence<I...>) {
            std::string parts;
            const auto& positions = delta.updated;
            ((parts += (I == 0 ? "" : ", ") +
                       (std::get<I>(positions).has_value()
                            ? arrival_text<std::tuple_element_t<I, V>,
                                           typename std::tuple_element_t<I, typename D::updated_type>::value_type>(
                                  *std::get<I>(positions))
                            : std::string{"null"})),
             ...);
            if constexpr (sizeof...(I) == 1) {
                parts += ','; // EXPR-8
            }
            return "(" + parts + ")";
        }(std::make_index_sequence<std::tuple_size_v<V>>{});
        return hglrt::detail::tuple_delta_text(arrival_name<V, D>(), delta, updated);
    }
}

/// The text of a publication: its delta's, a window position named as one,
/// and the value the result held, where it held one.
template <class T, class D>
std::string seen_text(const Seen<T, D>& seen) {
    if (seen.written != nullptr) {
        if constexpr (!publishes_whole<T>) {
            if (seen.written->index() == 0) {
                return arrival_text<T, D>(std::get<0>(*seen.written));
            }
        }
        return text_of(*seen.written);
    }
    std::string text;
    if constexpr (hglrt::detail::is_nullable_delta<D>::value && publishes_whole<T>) {
        // "the two are one": the delta is written as the value it holds.
        text = text_of(seen.published->value);
    } else {
        text = arrival_text<T, D>(*seen.published);
    }
    if constexpr (!publishes_whole<T>) {
        // A recorded instant where the result held no whole value (a part
        // not valid, or a window short of its minimum, TYPE-11) holds
        // nothing to name; a nullable T that held a null names it (TST-4).
        if (seen.held != nullptr && seen.held->has_value()) {
            text += ", holding " + text_of(**seen.held);
        }
    }
    return text;
}
} // namespace detail

/// Where two traces of one delta type first differ (TST-4: "compare presence,
/// exact present data, and shape/length ... A mismatch identifies the first
/// differing cycle/time and expected/observed data"): none where they are
/// the same. They are the same where they have the same publications, each
/// as long after its run's start as the other's, and equal by the language's
/// equality (OPS-2: a NaN is equal to nothing). "Trailing placeholders have
/// no effect" (TST-6). A timed trace's instants are read against the run the
/// other trace is of, where it is one. With a `tolerance`, the data's numbers
/// are compared with it, and a mismatch of two gives both and the tolerance.
template <class Left, class Right, class Within = Exactly>
std::optional<std::string> difference(const Left& left, const Right& right, Within within = {}) {
    // The held C++ type alone loses the distinction between a window and a
    // list (TYPE-11): the two traces' deltas must be one type as well.
    static_assert(std::is_same_v<typename detail::trace_of<Left>::delta,
                                 typename detail::trace_of<Right>::delta>,
                  "hglrt::testing::difference: two traces of one delta type");
    // NUM-4: a bad option fails for empty traces as well.
    within.check();
    // TST-4, TST-16: compare two recordings by their recorded instants.
    // Only a written expectation needs the other operand's time origin.
    const auto left_start = detail::start_of(left);
    const auto right_start = detail::start_of(right);
    const auto start = left_start && right_start ? std::nullopt : (left_start ? left_start : right_start);
    const auto ours = detail::relative(left, start);
    const auto theirs = detail::relative(right, start);
    std::string ours_name = detail::name_of(left);
    std::string theirs_name = detail::name_of(right);
    if (ours_name == theirs_name) {
        ours_name = "the left one";
        theirs_name = "the right one";
    }
    const auto differ = [&](const TraceKey& key, const std::string& ours_text,
                            const std::string& theirs_text) {
        // Retain a relative mismatch time when the runs have a common start.
        const auto shown = left_start == right_start ? detail::relative_key(key, left_start) : key;
        return "the traces differ at " + detail::key_text(shown) + ": " + ours_name + " has " + ours_text +
               ", and " + theirs_name + " has " + theirs_text;
    };
    const std::size_t both = std::min(ours.size(), theirs.size());
    for (std::size_t index = 0; index < both; ++index) {
        const auto& mine = ours[index];
        const auto& other = theirs[index];
        if (mine.key != other.key) {
            // The one that publishes first has a publication the other has
            // not.
            if (detail::before(mine.key, other.key)) {
                return differ(mine.key, detail::seen_text(mine), "nothing");
            }
            return differ(other.key, "nothing", detail::seen_text(other));
        }
        if (!detail::same_cell<Left, Right>(mine, other, within)) {
            return differ(mine.key, detail::seen_text(mine), detail::seen_text(other)) + within.said();
        }
    }
    if (ours.size() > both) {
        return differ(ours[both].key, detail::seen_text(ours[both]), "nothing");
    }
    if (theirs.size() > both) {
        return differ(theirs[both].key, "nothing", detail::seen_text(theirs[both]));
    }
    return std::nullopt;
}

/// TST-4: compare the concrete recording of the branch taken.
template <class... Left, class... Right, class Within = Exactly>
std::optional<std::string> difference(const TraceChoice<Left...>& left,
                                      const TraceChoice<Right...>& right, Within within = {}) {
    return std::visit(
        [&](const auto& ours, const auto& theirs) { return difference(ours, theirs, within); },
        left.recording, right.recording);
}

template <class... Left, class Right, class Within = Exactly>
std::optional<std::string> difference(const TraceChoice<Left...>& left, const Right& right,
                                      Within within = {}) {
    return std::visit([&](const auto& selected) { return difference(selected, right, within); },
                      left.recording);
}

template <class Left, class... Right, class Within = Exactly>
std::optional<std::string> difference(const Left& left, const TraceChoice<Right...>& right,
                                      Within within = {}) {
    return std::visit([&](const auto& selected) { return difference(left, selected, within); },
                      right.recording);
}

/// Whether two traces are the same (TST-4), as `difference` has it.
template <class Left, class Right, class Within = Exactly>
bool same(const Left& left, const Right& right, Within within = {}) {
    return !difference(left, right, within).has_value();
}

// ---- What a trace written out publishes (CEVAL-2, TST-9, TST-16) ---------

/// The delta that publishing a whole value of `T` records where it needs
/// nothing of what was held before, and `T`'s temporal form says it beside
/// its other code: a static `delta(value)` (structs.h: an atomic struct's).
/// A struct's, a tuple's and a list's are their `Publisher`'s, which keep
/// what each part held.
template <class T>
struct whole_publication;

namespace detail {
template <class T>
delta_t<T> whole_delta(const T& value, std::size_t size);

/// What each cell of a trace of a T publishes, in order, a whole one as the
/// delta that replaces what the value held (TST-9: "a T whole, which
/// replaces what the input held"; TST-16: "A T published whole is held as
/// its delta too"). A T that publishes whole is its own delta, a nullable's
/// the `nullable_delta` that holds the same; a nullable whose payload does
/// not publish whole records a published null, or what it holds as its
/// payload published whole records it; any other whole value records what
/// `whole_publication` says. A list, a fixed list and a tuple keep what
/// each of their positions holds, below, at any depth, and a header of
/// this library that declares a value type whose whole cell needs more of
/// what the earlier cells left specializes it for that type (structs.h: a
/// struct, each field; keyed.h: a set, a dictionary).
template <class T>
class Publisher {
  public:
    delta_t<T> operator()(const Cell<T>& cell) {
        valid_ = valid_ || gives(cell);
        if constexpr (publishes_whole<T>) {
            return hglrt::detail::published_value<delta_t<T>>(cell);
        } else if (cell.index() == 0) {
            return std::get<0>(cell);
        } else if constexpr (hglrt::detail::is_optional<T>::value) {
            const T& value = std::get<1>(cell).value;
            if (!value.has_value()) {
                return delta_t<T>{};
            }
            return delta_t<T>{whole_delta(*value, 0)};
        } else {
            return whole_publication<T>::delta(std::get<1>(cell).value);
        }
    }

    /// Whether the cells so far leave it with a value.
    [[nodiscard]] bool valid() const { return valid_; }
    /// A part of a delta gave it one, of a T that publishes whole.
    void given() { valid_ = true; }

  private:
    /// TIME-7: a nullable's delta that sets no part of its payload gives it none.
    static bool gives([[maybe_unused]] const Cell<T>& cell) {
        if constexpr (!publishes_whole<T> && hglrt::detail::is_optional<T>::value) {
            if (const auto* change = std::get_if<0>(&cell); change != nullptr && change->value.has_value()) {
                return hglrt::detail::sets_part<typename T::value_type>(*change->value);
            }
        }
        return true;
    }

    bool valid_ = false;
};

/// Whether `asks` is true of one of `writers`, a list or a tuple of them.
template <class Writers, class F>
bool any_writer(const Writers& writers, const F& asks) {
    if constexpr (requires { writers.begin(); }) {
        return std::ranges::any_of(writers, asks);
    } else {
        return std::apply([&asks](const auto&... writer) { return (asks(writer) || ...); }, writers);
    }
}

/// Whether one of the parts that `writers` publish has a value.
template <class Writers>
bool any_valid(const Writers& writers) {
    return any_writer(writers, [](const auto& writer) { return writer.valid(); });
}

/// Whether the cells so far give `writer` a value, or a list in it a length with no
/// value (TIME-7, TYPE-16): what an entry needs for a dictionary to add its key. A
/// writer that can hold a length says so itself (`holds`).
template <class W>
bool holds_entry(const W& writer) {
    if constexpr (requires { writer.holds(); }) {
        return writer.holds();
    } else {
        return writer.valid();
    }
}

/// Whether one of the parts that `writers` publish is what `holds_entry` asks.
template <class Writers>
bool any_holds(const Writers& writers) {
    return any_writer(writers, [](const auto& writer) { return holds_entry(writer); });
}

/// Puts in `updated` what `publish` gives of the writer of `key`'s entry, one of
/// `entries`, under the value of the key that the input holds (TYPE-25.4). A change that
/// sets no part adds no key (TIME-7): the value that later brings the key is the first.
template <class Entries, class Updated, class F>
void publish_entry(Entries& entries, const typename Entries::key_type& key, Updated& updated, const F& publish) {
    const auto [at, added] = entries.try_emplace(key);
    updated.insert_or_assign(at->first, publish(at->second));
    if (added && !holds_entry(at->second)) {
        entries.erase(at);
    }
}

/// Clears `writer`, that of a part which a delta names in `removed` (TYPE-16). One
/// with no value has none to lose and stays as it is, the size of a growing list
/// that lost every value included (TYPE-16h.6), as at an endpoint.
template <class W>
void lose(W& writer) {
    if (writer.valid()) {
        writer = W{};
    }
}

/// What a position of a list or a tuple publishes for its part of a cell
/// written whole: the part itself where it publishes whole, and otherwise
/// its own cell written whole, from what the position held.
template <class V>
delta_t<V> whole_part(Publisher<V>& position, const V& value) {
    if constexpr (publishes_whole<V>) {
        position.given();
        return hglrt::detail::published_value<delta_t<V>>(value);
    } else {
        return position(Cell<V>{Whole<V>{value}});
    }
}

/// Publishes `change`, a position's part of a delta, to the position, which
/// keeps what a later cell needs, and gives the part as published: each key in
/// it is named by the value that the input holds of it (TYPE-25.4).
template <class V>
delta_t<V> changed_part(Publisher<V>& position, const delta_t<V>& change) {
    if constexpr (publishes_whole<V>) {
        position.given();
        return change;
    } else {
        return position(Cell<V>{change});
    }
}

/// A growing list's cells (TYPE-16): a delta as it is, and a whole list as
/// each position it gives, each as its part publishes from what the
/// position held, the tail past them removed, and the new size where it
/// moves ("on a shrink names the tail positions it drops in `removed`").
/// What each position holds is kept, so that a list of lists, read whole
/// at an inner position, is published from what that position held.
template <class V>
class Publisher<list<V>> {
  public:
    Publisher() = default;

    /// One that holds `size` positions, each holding nothing.
    explicit Publisher(std::size_t size) : positions_(size) {}

    list_delta<list<V>> operator()(const Cell<list<V>>& cell) {
        given_ = true;
        if (cell.index() == 0) {
            const list_delta<list<V>>& delta = std::get<0>(cell);
            list_delta<list<V>> made = delta;
            const std::size_t size = hglrt::detail::list_size_after(positions_.size(), delta);
            positions_.resize(size);
            for (const i64 position : delta.removed) {
                if (position >= 0 && static_cast<std::size_t>(position) < size) {
                    lose(positions_[static_cast<std::size_t>(position)]);
                }
            }
            for (const auto& [position, change] : delta.updated) {
                if (position >= 0 && static_cast<std::size_t>(position) < size) {
                    made.updated.insert_or_assign(
                        position, changed_part(positions_[static_cast<std::size_t>(position)], change));
                }
            }
            return made;
        }
        const list<V>& whole = std::get<1>(cell).value;
        list_delta<list<V>> delta;
        for (std::size_t position = whole.size(); position < positions_.size(); ++position) {
            delta.removed.insert(static_cast<i64>(position));
        }
        if (whole.size() != positions_.size()) {
            delta.size_modified = static_cast<i64>(whole.size());
        }
        positions_.resize(whole.size());
        for (std::size_t position = 0; position < whole.size(); ++position) {
            // A position held as its element's own type: an element of a
            // `list<bool>` is a bit, not a `bool` to refer to.
            const V element = whole[position];
            delta.updated.emplace(static_cast<i64>(position), whole_part(positions_[position], element));
        }
        return delta;
    }

    /// A growing list is valid with no position, once it is given, and otherwise
    /// where a position is.
    [[nodiscard]] bool valid() const { return given_ && (positions_.empty() || any_valid(positions_)); }
    /// Given, it has a length where it has no value.
    [[nodiscard]] bool holds() const { return given_; }

  private:
    std::vector<Publisher<V>> positions_{};
    bool given_ = false;
};

/// A fixed list's cells (TYPE-16): a delta as it is, and a whole list as
/// each of its positions, which a fixed list keeps.
template <class V, std::size_t N>
class Publisher<std::array<V, N>> {
  public:
    Publisher() = default;
    explicit Publisher(std::size_t) {}

    list_delta<std::array<V, N>> operator()(const Cell<std::array<V, N>>& cell) {
        given_ = true;
        if (cell.index() == 0) {
            const list_delta<std::array<V, N>>& delta = std::get<0>(cell);
            list_delta<std::array<V, N>> made = delta;
            for (const i64 position : delta.removed) {
                if (position >= 0 && static_cast<std::size_t>(position) < N) {
                    lose(positions_[static_cast<std::size_t>(position)]);
                }
            }
            for (const auto& [position, change] : delta.updated) {
                if (position >= 0 && static_cast<std::size_t>(position) < N) {
                    made.updated.insert_or_assign(
                        position, changed_part(positions_[static_cast<std::size_t>(position)], change));
                }
            }
            return made;
        }
        const std::array<V, N>& whole = std::get<1>(cell).value;
        list_delta<std::array<V, N>> delta;
        for (std::size_t position = 0; position < N; ++position) {
            delta.updated.emplace(static_cast<i64>(position),
                                  whole_part(positions_[position], whole[position]));
        }
        return delta;
    }

    [[nodiscard]] bool valid() const { return N == 0 ? given_ : any_valid(positions_); }
    [[nodiscard]] bool holds() const { return N == 0 ? given_ : any_holds(positions_); }

  private:
    std::array<Publisher<V>, N> positions_{};
    bool given_ = false;
};

/// A tuple's cells (TYPE-16c): a delta as it is, whose removed positions then
/// have no value (`lose`), and a whole tuple as each of its positions.
template <class... V>
class Publisher<std::tuple<V...>> {
  public:
    using D = delta_t<std::tuple<V...>>;

    Publisher() = default;
    explicit Publisher(std::size_t) {}

    D operator()(const Cell<std::tuple<V...>>& cell)
        requires(sizeof...(V) != 0)
    {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            if (cell.index() == 0) {
                const D& delta = std::get<0>(cell);
                D made = delta;
                (
                    [&] {
                        if (delta.removed.contains(static_cast<i64>(I))) {
                            lose(std::get<I>(positions_));
                        }
                        if (std::get<I>(delta.updated).has_value()) {
                            std::get<I>(made.updated) =
                                changed_part(std::get<I>(positions_), *std::get<I>(delta.updated));
                        }
                    }(),
                    ...);
                return made;
            }
            const std::tuple<V...>& whole = std::get<1>(cell).value;
            return D{typename D::updated_type{whole_part(std::get<I>(positions_), std::get<I>(whole))...}};
        }(std::index_sequence_for<V...>{});
    }

    /// `tuple<>` is its own delta (TYPE-16), and has one value.
    std::tuple<> operator()(const std::tuple<>& cell)
        requires(sizeof...(V) == 0)
    {
        given_ = true;
        return cell;
    }

    [[nodiscard]] bool valid() const { return sizeof...(V) == 0 ? given_ : any_valid(positions_); }
    [[nodiscard]] bool holds() const { return sizeof...(V) == 0 ? given_ : any_holds(positions_); }
    /// `tuple<>` publishes whole.
    void given() { given_ = true; }

  private:
    std::tuple<Publisher<V>...> positions_{};
    bool given_ = false;
};

/// The delta that publishing `value` whole records, to a value that held
/// `size` positions, each holding nothing, where it is a list: a T that
/// publishes whole, itself (a nullable's, the `nullable_delta` that holds
/// it), and any other, what its cell written whole publishes (`Publisher`).
template <class T>
delta_t<T> whole_delta(const T& value, std::size_t size) {
    if constexpr (publishes_whole<T>) {
        static_cast<void>(size);
        return hglrt::detail::published_value<delta_t<T>>(value);
    } else if constexpr (requires { whole_publication<T>::delta(value); }) {
        static_cast<void>(size);
        return whole_publication<T>::delta(value);
    } else if constexpr (std::is_constructible_v<Publisher<T>, std::size_t>) {
        Publisher<T> publish(size);
        return publish(Cell<T>{Whole<T>{value}});
    } else {
        // A set or a dictionary (keyed.h) holds no positions.
        static_cast<void>(size);
        Publisher<T> publish;
        return publish(Cell<T>{Whole<T>{value}});
    }
}

/// What each cell of a trace written out of a T, whose HGL delta is D,
/// publishes, in order (TST-9, TST-16): a delta as it is, and a whole value
/// as the delta that replaces what the input held. Where D is
/// `delta_t<T>`, the `Publisher` of T says. Otherwise T holds a window as
/// the list of its samples, and D records the window's arrival (TYPE-11,
/// TYPE-16): the specializations below keep what each position or entry
/// held, as `Publisher` does, and give D. A whole value holds no window's
/// samples but where it is empty, `[]`, `{:}` or `([], 3)`, which TIME-7
/// publishes: it removes what was held. A window given whole, which has
/// no arrival, fails (`window_written_whole`).
template <class T, class D>
class Writer {
  public:
    D operator()(const Cell<T, D>& cell) {
        if constexpr (same) {
            return publish_(cell);
        } else if constexpr (publishes_whole<T>) {
            return whole(cell);
        } else {
            if (cell.index() == 0) {
                return changed(std::get<0>(cell));
            }
            return whole(std::get<1>(cell).value);
        }
    }

    /// The delta that publishing `value` whole records here.
    D whole(const T& value) {
        given_ = true;
        if constexpr (same) {
            return whole_part(publish_, value);
        } else if constexpr (held_window) {
            // TYPE-11: a window held as the list of its samples names no
            // arrival, even where D, an `any`, could box the list.
            static_cast<void>(value);
            window_written_whole();
        } else if constexpr (hglrt::detail::publishes_value<D, T>) {
            return hglrt::detail::published_value<D>(value);
        } else if constexpr (hglrt::detail::is_recursive<T>::value && hglrt::detail::is_nullable_delta<D>::value) {
            // TYPE-6, TYPE-16: a nullable that holds itself, `recursive<P>`,
            // records a null published, or its payload published whole,
            // from nothing held, as `Publisher` of a nullable does. It is
            // no window.
            using Payload = typename T::value_type;
            using PayloadDelta = typename D::delta_type;
            if (!value.has_value()) {
                return D{};
            }
            if constexpr (std::is_same_v<PayloadDelta, Payload>) {
                return D{*value};
            } else {
                static_assert(std::is_same_v<PayloadDelta, delta_t<Payload>>,
                              "TYPE-16: a recursive nullable's delta holds its payload's delta");
                return D{whole_delta(*value, 0)};
            }
        } else {
            static_cast<void>(value);
            window_written_whole();
        }
    }

    /// Keeps what publishing `change` here leaves held, and gives it as
    /// published (`changed_part`).
    D changed(const D& change) {
        given_ = true;
        if constexpr (same) {
            return changed_part(publish_, change);
        } else {
            return change;
        }
    }

    [[nodiscard]] bool valid() const {
        if constexpr (same) {
            return publish_.valid();
        } else {
            return given_;
        }
    }
    [[nodiscard]] bool holds() const {
        if constexpr (same) {
            return holds_entry(publish_);
        } else {
            return given_;
        }
    }

  private:
    static constexpr bool same = std::is_same_v<D, delta_t<T>>;
    // A growing list whose delta is no list's change is a window's
    // samples (TYPE-11): its delta is one arrival. A list of windows is
    // the specialization below, whose delta is a `list_delta`. An atomic
    // list is its own delta (TYPE-9, TYPE-16: "`atomic<V>`: V") and
    // publishes whole.
    static constexpr bool held_window = !same && !std::is_same_v<T, D> && hglrt::detail::is_list<T>::value &&
                                        !hglrt::detail::is_list_delta<D>::value;
    // What T's `Publisher` keeps, where it gives D; nothing otherwise.
    std::conditional_t<same, Publisher<T>, std::monostate> publish_{};
    bool given_ = false;
};

/// A growing list whose positions hold a window, at any depth: a whole
/// list removes the tail past it and gives the new size where it moves,
/// as `Publisher<list<V>>` does.
template <class V, class DV>
    requires(!std::is_same_v<list_delta<list<V>, DV>, delta_t<list<V>>>)
class Writer<list<V>, list_delta<list<V>, DV>> {
  public:
    using D = list_delta<list<V>, DV>;

    D operator()(const Cell<list<V>, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole(const list<V>& value) {
        given_ = true;
        D delta;
        for (std::size_t position = value.size(); position < positions_.size(); ++position) {
            delta.removed.insert(static_cast<i64>(position));
        }
        if (value.size() != positions_.size()) {
            delta.size_modified = static_cast<i64>(value.size());
        }
        positions_.resize(value.size());
        for (std::size_t position = 0; position < value.size(); ++position) {
            const V element = value[position];
            delta.updated.emplace(static_cast<i64>(position), positions_[position].whole(element));
        }
        return delta;
    }

    D changed(const D& change) {
        given_ = true;
        D made = change;
        const std::size_t size = hglrt::detail::list_size_after(positions_.size(), change);
        positions_.resize(size);
        for (const i64 position : change.removed) {
            if (position >= 0 && static_cast<std::size_t>(position) < size) {
                lose(positions_[static_cast<std::size_t>(position)]);
            }
        }
        for (const auto& [position, part] : change.updated) {
            if (position >= 0 && static_cast<std::size_t>(position) < size) {
                made.updated.insert_or_assign(position,
                                              positions_[static_cast<std::size_t>(position)].changed(part));
            }
        }
        return made;
    }

    [[nodiscard]] bool valid() const { return given_ && (positions_.empty() || any_valid(positions_)); }
    /// Given, it has a length where it has no value.
    [[nodiscard]] bool holds() const { return given_; }

  private:
    std::vector<Writer<V, DV>> positions_{};
    bool given_ = false;
};

/// A fixed list whose positions hold a window: a whole one gives each
/// position, none where it has none (`list<rolling_window<i64, 3>, 0>`).
template <class V, std::size_t N, class DV>
    requires(!std::is_same_v<list_delta<std::array<V, N>, DV>, delta_t<std::array<V, N>>>)
class Writer<std::array<V, N>, list_delta<std::array<V, N>, DV>> {
  public:
    using D = list_delta<std::array<V, N>, DV>;

    D operator()(const Cell<std::array<V, N>, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole(const std::array<V, N>& value) {
        given_ = true;
        D delta;
        for (std::size_t position = 0; position < N; ++position) {
            delta.updated.emplace(static_cast<i64>(position), positions_[position].whole(value[position]));
        }
        return delta;
    }

    D changed(const D& change) {
        given_ = true;
        D made = change;
        for (const i64 position : change.removed) {
            if (position >= 0 && static_cast<std::size_t>(position) < N) {
                lose(positions_[static_cast<std::size_t>(position)]);
            }
        }
        for (const auto& [position, part] : change.updated) {
            if (position >= 0 && static_cast<std::size_t>(position) < N) {
                made.updated.insert_or_assign(position,
                                              positions_[static_cast<std::size_t>(position)].changed(part));
            }
        }
        return made;
    }

    [[nodiscard]] bool valid() const { return N == 0 ? given_ : any_valid(positions_); }
    [[nodiscard]] bool holds() const { return N == 0 ? given_ : any_holds(positions_); }

  private:
    std::array<Writer<V, DV>, N> positions_{};
    bool given_ = false;
};

/// A tuple one of whose positions holds a window: a whole one gives each
/// position, as `Publisher<std::tuple<V...>>` does.
template <class... V, class... DV>
    requires(sizeof...(V) == sizeof...(DV) &&
             !std::is_same_v<tuple_delta<std::tuple<V...>, DV...>, delta_t<std::tuple<V...>>>)
class Writer<std::tuple<V...>, tuple_delta<std::tuple<V...>, DV...>> {
  public:
    using D = tuple_delta<std::tuple<V...>, DV...>;

    D operator()(const Cell<std::tuple<V...>, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole(const std::tuple<V...>& value) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            return D{typename D::updated_type{std::get<I>(positions_).whole(std::get<I>(value))...}};
        }(std::index_sequence_for<V...>{});
    }

    D changed(const D& change) {
        D made = change;
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (
                [&] {
                    if (change.removed.contains(static_cast<i64>(I))) {
                        lose(std::get<I>(positions_));
                    }
                    if (std::get<I>(change.updated).has_value()) {
                        std::get<I>(made.updated) =
                            std::get<I>(positions_).changed(*std::get<I>(change.updated));
                    }
                }(),
                ...);
        }(std::index_sequence_for<V...>{});
        return made;
    }

    [[nodiscard]] bool valid() const { return any_valid(positions_); }
    [[nodiscard]] bool holds() const { return any_holds(positions_); }

  private:
    std::tuple<Writer<V, DV>...> positions_{};
};

/// A dictionary whose values hold a window (collections.h, keyed.h): a
/// whole one gives each entry and removes each key held that it lacks, as
/// `Publisher<dict<K, V>>` does.
template <class K, class V, class DV>
    requires(!std::is_same_v<dict_delta<K, V, DV>, delta_t<dict<K, V>>>)
class Writer<dict<K, V>, dict_delta<K, V, DV>> {
  public:
    using D = dict_delta<K, V, DV>;

    D operator()(const Cell<dict<K, V>, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole(const dict<K, V>& value) {
        given_ = true;
        D delta;
        for (const auto& given : value) {
            publish_entry(entries_, given.first, delta.updated,
                          [&given](auto& writer) { return writer.whole(given.second); });
        }
        for (auto at = entries_.begin(); at != entries_.end();) {
            if (value.contains(at->first)) {
                ++at;
            } else {
                delta.removed.insert(at->first);
                at = entries_.erase(at);
            }
        }
        return delta;
    }

    /// `change`, each key named by the value that the input holds of it
    /// (TYPE-25.4).
    D changed(const D& change) {
        given_ = true;
        D delta;
        for (const K& key : change.removed) {
            const auto at = entries_.find(key);
            delta.removed.insert(at == entries_.end() ? key : at->first);
            entries_.erase(key);
        }
        for (const auto& given : change.updated) {
            publish_entry(entries_, given.first, delta.updated,
                          [&given](auto& writer) { return writer.changed(given.second); });
        }
        return delta;
    }

    /// Any delta of a dictionary gives it a value, an empty one too (TIME-7).
    [[nodiscard]] bool valid() const { return given_; }

  private:
    /// What each key held publishes from, by key.
    dict<K, Writer<V, DV>> entries_{};
    bool given_ = false;
};

/// What each cell of a trace of a nullable composite publishes (TYPE-14,
/// TST-9): a null clears what was held, and a present value or delta
/// delegates to the payload's own `Writer<V, DV>`. Shared by nullable
/// collections and abstract structs (`nullable_collections.h`) and nullable
/// applied structs whose HGL delta `DV` is not `delta_t<V>` (TYPE-3, TYPE-16).
template <class V, class DV = delta_t<V>>
class NullableWriter {
  public:
    using D = nullable_delta<V, DV>;

    D operator()(const Cell<std::optional<V>, D>& cell) {
        if (cell.index() == 0) {
            return changed(std::get<0>(cell));
        }
        return whole(std::get<1>(cell).value);
    }

    D whole(const std::optional<V>& value) {
        if (!value.has_value()) {
            return null();
        }
        null_ = false;
        return D{held_.whole(*value)};
    }

    /// `change`, each key in it named by the value that the input holds of it
    /// (TYPE-25.4).
    D changed(const D& change) {
        if (!change.value.has_value()) {
            return null();
        }
        D made{held_.changed(*change.value)};
        null_ = null_ && !held_.valid();
        return made;
    }

    [[nodiscard]] bool valid() const { return null_ || held_.valid(); }
    [[nodiscard]] bool holds() const { return null_ || holds_entry(held_); }

  private:
    D null() {
        held_ = Writer<V, DV>{};
        null_ = true;
        return {};
    }

    Writer<V, DV> held_{};
    bool null_ = false;
};

template <class V, class DV>
    requires(!publishes_whole<std::optional<V>> &&
             !std::is_same_v<nullable_delta<V, DV>, delta_t<std::optional<V>>>)
class Writer<std::optional<V>, nullable_delta<V, DV>> : public NullableWriter<V, DV> {};
} // namespace detail

/// The items core's `replay` is given for the dense trace `trace` of a run
/// that starts at `start` (CEVAL-2): "dense position i is the start plus i
/// smallest steps. A dense placeholder locates any later entries and adds no
/// replay entry or run bound." A cell written whole is given as the delta
/// that replaces what the input held (TST-9). (TIME-7 has a whole value
/// published tick even where it changes nothing, an empty list given an
/// input that holds none: the delta then names no change, and core's
/// `replay` is given no more than the delta.)
template <class C>
Recorded<typename detail::value_of_cell<C>::delta>
replay_items(const std::vector<std::optional<C>>& trace, datetime start) {
    using T = typename detail::value_of_cell<C>::type;
    using D = typename detail::value_of_cell<C>::delta;
    Recorded<D> items;
    detail::Writer<T, D> publish;
    for (const auto& seen : detail::relative(trace, start)) {
        items.emplace_back(add__datetime_duration(start, std::get<duration>(seen.key)),
                           publish(*seen.written));
    }
    return items;
}

/// The items `replay` is given for the timed trace `trace` (CEVAL-2, TST-7):
/// each entry at its instant, a duration key from the start. Its keys
/// strictly increase, and none is before the start.
template <class T, class D>
Recorded<D> replay_items(const Timed<T, D>& trace, datetime start) {
    Recorded<D> items;
    detail::Writer<T, D> publish;
    for (const auto& seen : detail::relative(trace, start)) {
        const duration after = std::get<duration>(seen.key);
        if (after < duration::zero()) {
            detail::before_start();
        }
        items.emplace_back(add__datetime_duration(start, after), publish(*seen.written));
    }
    return items;
}

/// A recorded trace already holds the absolute times and deltas that
/// core's replay takes (CEVAL-2, CEVAL-4).
template <class T, class D>
Recorded<D> replay_items(const Recording<T, D>& trace, datetime start) {
    if (!trace.entries.empty() && std::get<0>(trace.entries.front()) < start) {
        detail::before_start();
    }
    return trace.entries;
}

/// TYPE-14, TYPE-16: replay a recording at a nullable input, widening each
/// delta and leaving its timestamp in place. Missing cycles have no entry.
template <class TargetDelta, class T, class D>
Recorded<TargetDelta> replay_items_as(const Recording<T, D>& trace, datetime start) {
    if (!trace.entries.empty() && std::get<0>(trace.entries.front()) < start) {
        detail::before_start();
    }
    Recorded<TargetDelta> items;
    for (const auto& [at, delta] : trace.entries) {
        items.emplace_back(at, TargetDelta{delta});
    }
    return items;
}

/// CTRL-10, CEVAL-2: replay the selected recording with the usual start check.
template <class... Recordings>
auto replay_items(const TraceChoice<Recordings...>& trace, datetime start) {
    return std::visit([&](const auto& selected) { return replay_items(selected, start); },
                      trace.recording);
}

/// TYPE-14: apply nullable widening to the selected recording.
template <class TargetDelta, class... Recordings>
Recorded<TargetDelta> replay_items_as(const TraceChoice<Recordings...>& trace, datetime start) {
    return std::visit([&](const auto& selected) { return replay_items_as<TargetDelta>(selected, start); },
                      trace.recording);
}

/// What a `const fn` is given for a trace (TST-16): "for a result type T a
/// `list<tuple<datetime, delta<T>>>`, one tuple for each publication, in
/// time order". An eval's trace gives what its run recorded. A trace
/// written out has no run: a dense position, and a duration key, is that
/// long after the earliest start, and an instant key is that instant; a
/// cell written whole is the delta it publishes.
template <class T, class D>
Recorded<D> publications(const Recording<T, D>& trace) {
    return trace.entries;
}

/// TST-16: only the selected recording supplies publications.
template <class... Recordings>
auto publications(const TraceChoice<Recordings...>& trace) {
    return std::visit([](const auto& selected) { return publications(selected); }, trace.recording);
}

template <class Trace>
Recorded<typename detail::trace_of<Trace>::delta> publications(const Trace& trace) {
    using T = typename detail::trace_of<Trace>::type;
    using D = typename detail::trace_of<Trace>::delta;
    Recorded<D> items;
    detail::Writer<T, D> publish;
    for (const auto& seen : detail::relative(trace, std::nullopt)) {
        const datetime at = std::holds_alternative<duration>(seen.key)
                                ? add__datetime_duration(earliest_start(), std::get<duration>(seen.key))
                                : std::get<datetime>(seen.key);
        items.emplace_back(at, publish(*seen.written));
    }
    return items;
}

} // namespace hglrt::testing

namespace hglrt {

/// A whole trace cell prints the value it holds (TST-5).
template <class T>
struct value_form<testing::Whole<T>> {
    static std::string text(const testing::Whole<T>& cell) { return text_of(cell.value); }
};

} // namespace hglrt
