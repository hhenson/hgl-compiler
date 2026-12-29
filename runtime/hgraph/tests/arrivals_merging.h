// What the arrivals tests share: structs as the compiler writes them, and the
// check of what `conflate` publishes against what the offers publish one by one
// (CSVC-11). The check runs in several files, a few forms in each, as one compile
// of them all takes 2.5 GB under the sanitizers.
//
// Random offers of each form go to two outputs in one simulated run, in a
// cycle each to the one and merged in one evaluation to the other. The two hold
// the same after each batch, and each wakes its reader for a net change alone.
#pragma once

#include <hglrt/arrivals.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <optional>
#include <random>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt_arrivals_test {

using hglrt::i64;

/// `struct Pair { a: i64, b: i64 }` and its delta, as the compiler writes them.
struct Pair {
    i64 a{};
    i64 b{};
    friend bool operator==(const Pair&, const Pair&) = default;
};
/// `struct Deep { pair: Pair, maybe: Pair?, note: i64? }`.
struct Deep {
    Pair pair{};
    std::optional<Pair> maybe{};
    std::optional<i64> note{};
    friend bool operator==(const Deep&, const Deep&) = default;
};

struct Sides {
    std::optional<Pair> left{};
    std::optional<Pair> right{};
    friend bool operator==(const Sides&, const Sides&) = default;
};

namespace d_ {
struct Pair {
    std::optional<i64> a{};
    std::optional<i64> b{};
    hglrt::set<hglrt::str> removed_{};
    friend bool operator==(const Pair&, const Pair&) = default;
};
} // namespace d_

} // namespace hglrt_arrivals_test

namespace t = hglrt_arrivals_test;

template <>
struct hglrt::delta_of<t::Pair> {
    using type = t::d_::Pair;
};

namespace hglrt_arrivals_test::d_ {
struct Deep {
    std::optional<d_::Pair> pair{};
    std::optional<hglrt::delta_t<std::optional<t::Pair>>> maybe{};
    std::optional<hglrt::delta_t<std::optional<i64>>> note{};
    hglrt::set<hglrt::str> removed_{};
    friend bool operator==(const Deep&, const Deep&) = default;
};
struct Sides {
    std::optional<hglrt::delta_t<std::optional<t::Pair>>> left{};
    std::optional<hglrt::delta_t<std::optional<t::Pair>>> right{};
    hglrt::set<hglrt::str> removed_{};
    friend bool operator==(const Sides&, const Sides&) = default;
};
} // namespace hglrt_arrivals_test::d_

template <>
struct hglrt::delta_of<t::Sides> {
    using type = t::d_::Sides;
};
template <>
struct hglrt::fields<t::Sides> {
    static constexpr auto members = std::tuple{&t::Sides::left, &t::Sides::right};
};
template <>
struct hglrt::fields<t::d_::Sides> {
    static constexpr auto members = std::tuple{&t::d_::Sides::left, &t::d_::Sides::right};
};
template <>
struct hglrt::type_named<t::d_::Sides> {
    static constexpr std::string_view name = "delta<test::Sides>";
    static constexpr std::array<std::string_view, 2> fields{"left", "right"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::delta_of<t::Deep> {
    using type = t::d_::Deep;
};
template <>
struct hglrt::fields<t::Pair> {
    static constexpr auto members = std::tuple{&t::Pair::a, &t::Pair::b};
};
template <>
struct hglrt::fields<t::d_::Pair> {
    static constexpr auto members = std::tuple{&t::d_::Pair::a, &t::d_::Pair::b};
};
template <>
struct hglrt::type_named<t::d_::Pair> {
    static constexpr std::string_view name = "delta<test::Pair>";
    static constexpr std::array<std::string_view, 2> fields{"a", "b"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<t::Deep> {
    static constexpr auto members = std::tuple{&t::Deep::pair, &t::Deep::maybe, &t::Deep::note};
};
template <>
struct hglrt::fields<t::d_::Deep> {
    static constexpr auto members = std::tuple{&t::d_::Deep::pair, &t::d_::Deep::maybe, &t::d_::Deep::note};
};
template <>
struct hglrt::type_named<t::d_::Deep> {
    static constexpr std::string_view name = "delta<test::Deep>";
    static constexpr std::array<std::string_view, 3> fields{"pair", "maybe", "note"};
    static constexpr bool delta = true;
};
template <>
struct std::hash<t::Pair> {
    std::size_t operator()(const t::Pair& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<t::Deep> {
    std::size_t operator()(const t::Deep& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<t::Sides> {
    std::size_t operator()(const t::Sides& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hgraph::native_bundle<t::Pair> {
    using schema = NominalBundle<"test.arrivals", "Pair", false, BundleParents<>, BundleArguments<>,
                                 Field<"a", Int>, Field<"b", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Pair>::members;
};
template <>
struct hgraph::native_bundle<t::Deep> {
    using schema = NominalBundle<"test.arrivals", "Deep", false, BundleParents<>, BundleArguments<>,
                                 Field<"pair", native_bundle<t::Pair>::schema>,
                                 Field<"maybe", Optional<native_bundle<t::Pair>::schema>>,
                                 Field<"note", Optional<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::Deep>::members;
};

template <>
struct hgraph::native_bundle<t::Sides> {
    using schema = NominalBundle<"test.arrivals", "Sides", false, BundleParents<>, BundleArguments<>,
                                 Field<"left", Optional<native_bundle<t::Pair>::schema>>,
                                 Field<"right", Optional<native_bundle<t::Pair>::schema>>>;
    static constexpr auto members = ::hglrt::fields<t::Sides>::members;
};

namespace hglrt_arrivals_test {

using hglrt::dict_delta;
using hglrt::list;
using hglrt::list_delta;
using hglrt::nullable_delta;
using hglrt::set;
using hglrt::set_delta;
using hglrt::str;
using hglrt::channels::Arrivals;
using hglrt::channels::Conflated;
using hgraph::Field;
using hgraph::Optional;
using hgraph::TS;
using hgraph::TSD;
using hgraph::TSL;
using hgraph::TSS;

using Int = TS<i64>;
using PairTS = hgraph::NativeTSB<Pair>;
using PairD = t::d_::Pair;
template <class C>
using Growing = TSL<C, hgraph::unbounded_tsl_size>;
using Rows = Growing<Int>;
using Pairs = TSD<i64, PairTS>;

/// `delta<R>` of the form of R.
template <class Schema>
using Change = typename hglrt::endpoint_read<Schema>::delta_type;

// ---- A delta as text --------------------------------------------------------------

template <class T>
std::string text(const T& value);

template <class Range, class Each>
std::string joined(const Range& range, Each each) {
    std::vector<std::string> parts;
    for (const auto& part : range) {
        parts.push_back(each(part));
    }
    std::ranges::sort(parts);
    std::string all;
    for (const std::string& part : parts) {
        all += (all.empty() ? "" : " ") + part;
    }
    return all;
}
template <class D>
std::string entries(const D& change) {
    return "{" + joined(change.updated, [](const auto& entry) { return text(entry.first) + ":" + text(entry.second); }) +
           " -" + joined(change.removed, [](const auto& key) { return text(key); });
}
template <class D>
std::string parts(const D& change) {
    std::string all = "(";
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        ((all += (I == 0 ? "" : " ") + text(hglrt::channels::detail::part_of<I>(change))), ...);
    }(std::make_index_sequence<[] {
        if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
            return std::tuple_size_v<typename D::updated_type>;
        } else {
            return std::tuple_size_v<std::remove_cvref_t<decltype(hglrt::fields<D>::members)>>;
        }
    }()>{});
    if constexpr (hglrt::struct_change<D>) {
        all += change.removed_.empty() ? "" : " -" + joined(change.removed_, [](const str& name) { return name; });
    } else {
        all += change.removed.empty() ? "" : " -" + joined(change.removed, [](i64 position) { return text(position); });
    }
    return all + ")";
}
template <class T>
std::string text(const T& value) {
    if constexpr (std::is_same_v<T, i64>) {
        return std::to_string(value);
    } else if constexpr (hglrt::detail::is_optional<T>::value) {
        return value.has_value() ? text(*value) : "_";
    } else if constexpr (hglrt::detail::is_nullable_delta<T>::value) {
        return value.value.has_value() ? "?" + text(*value.value) : "null";
    } else if constexpr (hglrt::detail::is_tuple_delta<T>::value) {
        return parts(value);
    } else if constexpr (requires { value.size_modified; }) {
        return entries(value) + " #" + text(value.size_modified) + "}";
    } else if constexpr (requires { value.updated; }) {
        return entries(value) + "}";
    } else if constexpr (requires { value.added; }) {
        return "{" + joined(value.added, [](i64 member) { return text(member); }) + " -" +
               joined(value.removed, [](i64 member) { return text(member); }) + "}";
    } else {
        return parts(value);
    }
}

// ---- What an output holds, as text ------------------------------------------------

/// A child that is not valid is `_`, and a dictionary's key with one is written.
template <class V>
std::string held(const V& view) {
    using S = hglrt::schema_of<V>;
    if constexpr (hglrt::detail::list_schema<S>::value) {
        std::string all = hglrt::fn_valid(view) ? "[" : "_[";
        for (std::size_t index = 0; index < view.size(); ++index) {
            all += (index == 0 ? "" : " ") + held(view[index]);
        }
        return all + "]";
    } else if constexpr (hglrt::detail::bundle<S>) {
        std::string all = "(";
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            ((all += (I == 0 ? "" : " ") + held(hglrt::child<I>(view))), ...);
        }(std::make_index_sequence<hglrt::detail::field_count<S>>{});
        return all + ")";
    } else if constexpr (requires { typename V::value_schema; }) {
        std::vector<std::string> parts;
        for (const auto& [key, child] : view.items()) {
            parts.push_back(text(hglrt::keyed_detail::key_of<i64>(key)) + ":" + held(child));
        }
        return (view.valid() ? "{" : "_{") + joined(parts, [](const std::string& part) { return part; }) + "}";
    } else if (!view.valid()) {
        return "_";
    } else if constexpr (std::is_same_v<S, TSS<i64>>) {
        return "{" + joined(*hglrt::whole<S>::read(view), [](i64 member) { return text(member); }) + "}";
    } else if constexpr (hglrt::detail::nullable_schema<S>::value) {
        const auto value = hglrt::endpoint_read<S>::value(view);
        if constexpr (std::is_same_v<std::remove_cvref_t<decltype(value)>, std::optional<t::Pair>>) {
            return value.has_value() ? "(" + text(value->a) + " " + text(value->b) + ")" : "null";
        } else if constexpr (std::is_same_v<std::remove_cvref_t<decltype(value)>, std::optional<t::Deep>>) {
            return value.has_value() ? text(value->pair.a) + " " + text(value->pair.b) + " " +
                                           (value->maybe ? text(value->maybe->a) + " " + text(value->maybe->b) : "null") +
                                           " " + text(value->note)
                                     : "null";
        } else if constexpr (std::is_same_v<std::remove_cvref_t<decltype(value)>, std::optional<t::Sides>>) {
            const auto pair = [](const std::optional<t::Pair>& field) {
                return field ? text(field->a) + " " + text(field->b) : "null";
            };
            return value ? pair(value->left) + " / " + pair(value->right) : "null";
        } else {
            return value.has_value() ? text(*value) : "null";
        }
    } else {
        return text(hglrt::endpoint_read<S>::delta(view));
    }
}

// ---- Random offers ----------------------------------------------------------------

struct Random {
    std::mt19937 bits;
    /// Whether a delta is for a value held whole inside a nullable. The
    /// generator does not track which payloads are present, so every such
    /// delta must be able to initialize an absent payload (TYPE-16).
    bool whole = false;

    i64 below(i64 bound) { return static_cast<i64>(bits() % static_cast<std::uint32_t>(bound)); }
    bool one_in(i64 count) { return below(count) == 0; }

    /// Whether a batch of the dictionary's deltas D removes a key and restores it.
    template <class D>
    bool restores() {
        if constexpr (requires { typename D::member_delta; } && !requires(D change) { change.size_modified; }) {
            return one_in(4);
        } else {
            return false;
        }
    }
    /// Of such a batch, the removal of `key` or what then restores it.
    template <class D>
    static D restore(i64 key, bool sets) {
        D made;
        if constexpr (requires { typename D::member_delta; }) {
            if (sets) {
                made.updated.emplace(key, typename D::member_delta{});
            } else {
                made.removed.insert(key);
            }
        }
        return made;
    }

    /// A delta that its form takes, whatever the result holds.
    template <class D>
    D make() {
        if constexpr (std::is_same_v<D, i64>) {
            return below(100);
        } else if constexpr (hglrt::detail::is_nullable_delta<D>::value) {
            const bool outer = std::exchange(whole, true);
            const D made = one_in(3) ? D{} : D{make<typename D::delta_type>()};
            whole = outer;
            return made;
        } else if constexpr (requires(D change) { change.added; }) {
            D made;
            for (i64 member = 0; member < 4; ++member) {
                if (one_in(3)) {
                    made.added.insert(member);
                } else if (one_in(3)) {
                    made.removed.insert(member);
                }
            }
            return made;
        } else if constexpr (requires { typename D::member_delta; }) {
            D made;
            using Entry = typename D::member_delta;
            i64 positions = 3;
            if constexpr (requires { made.size_modified; }) {
                if constexpr (hglrt::detail::is_list<typename D::list_type>::value) {
                    positions = 4;
                    if (one_in(4)) {
                        made.size_modified = below(6) - 1;
                        // One that drops by a count gives no position: the size it leaves is not known here.
                        positions = std::max(*made.size_modified, i64{0});
                    }
                }
            }
            for (i64 key = 0; key < positions; ++key) {
                if (one_in(3)) {
                    made.updated.emplace(key, make<Entry>());
                } else if (one_in(4)) {
                    made.removed.insert(key);
                }
            }
            return made;
        } else {
            D made{};
            std::size_t at = 0;
            const auto part_of = [&]<class Part>(std::optional<Part>& part) {
                if (whole || one_in(2)) {
                    part = make<Part>();
                } else if (one_in(3)) {
                    if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
                        made.removed.insert(static_cast<i64>(at));
                    } else {
                        made.removed_.emplace(hglrt::type_named<D>::fields[at]);
                    }
                }
                ++at;
            };
            if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
                std::apply([&](auto&... part) { (part_of(part), ...); }, made.updated);
            } else {
                std::apply([&](const auto... member) { (part_of(made.*member), ...); }, hglrt::fields<D>::members);
            }
            return made;
        }
    }
};

// ---- Two outputs ------------------------------------------------------------------

/// Whether a delta names a value that publishes whole, a scalar's or a
/// nullable's, which ticks on a repeat (END-2). All else ticks only where it
/// changes what is held, a nullable's delta that sets no part of it among them
/// (TIME-7).
template <class D>
bool names_a_value(const D& change) {
    if constexpr (requires { change.added; }) {
        return false;
    } else if constexpr (hglrt::detail::is_tuple_delta<D>::value) {
        return std::apply([](const auto&... part) { return ((part.has_value() && names_a_value(*part)) || ...); },
                          change.updated);
    } else if constexpr (requires { change.updated; }) {
        return std::ranges::any_of(change.updated, [](const auto& entry) { return names_a_value(entry.second); });
    } else if constexpr (hglrt::detail::is_nullable_delta<D>::value) {
        return !change.value.has_value() || names_a_value(*change.value);
    } else if constexpr (requires { hglrt::fields<D>::members; }) {
        return std::apply(
            [&](const auto... member) {
                return (((change.*member).has_value() && names_a_value(*(change.*member))) || ...);
            },
            hglrt::fields<D>::members);
    } else {
        return true;
    }
}

/// What an output is given in each cycle of a run, what it held as the cycle
/// ended and whether that was new, whether its `last_modified`, where it
/// had one, was then the cycle's time, and the delta its reader was woken with,
/// or none.
template <class D>
struct Side {
    std::vector<std::vector<D>> given;
    std::optional<hglrt::datetime> published_at;
    std::vector<std::string> held;
    std::vector<bool> changed;
    std::vector<std::optional<bool>> modified;
    std::vector<std::optional<std::string>> woke;
};
template <class Schema>
std::array<Side<Change<Schema>>, 2> sides;

/// Publishes what the side `which` is given, one cycle after another: to the
/// first as the plain call does, to the second as `conflate` does.
template <class Schema>
struct Publish {
    static constexpr auto name = "test::publish_side";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::Scalar<"which", i64> which, hgraph::DateTime now, hgraph::NodeScheduler scheduler,
                     hgraph::Out<Schema> out) {
        auto& side = sides<Schema>[static_cast<std::size_t>(which.value())];
        // TIME-7: what the writer saw must still be held after settlement.
        // END-5: read the publication time once notifications have settled.
        const auto before = held(out);
        if (side.published_at) {
            CHECK(side.held.back() == before);
            const auto last = hglrt::fn_last_modified(out);
            side.modified.push_back(last.has_value() ? std::optional{*last == *side.published_at} : std::nullopt);
        }
        if (side.held.size() == side.given.size()) {
            return;
        }
        side.published_at = now;
        const auto& given = side.given[side.held.size()];
        if (which.value() == 1 && !given.empty()) {
            hglrt::channels::publish_net(out, given, std::source_location::current());
        } else if (!given.empty()) {
            hglrt::publish_as_form(out, given.front(), std::source_location::current());
        }
        side.held.push_back(held(out));
        side.changed.push_back(side.held.back() != before);
        side.woke.emplace_back();
        scheduler.schedule(now + std::chrono::microseconds{1});
    }
};

/// Reads an output, as hgraph runs no node whose output nothing reads.
template <class Schema>
struct ReadSide {
    static constexpr auto name = "test::read_side";
    static void eval(hgraph::In<"side", Schema, hgraph::InputValidity::Unchecked> side,
                     hgraph::Scalar<"which", i64> which) {
        sides<Schema>[static_cast<std::size_t>(which.value())].woke.back() =
            text(hglrt::endpoint_read<Schema>::delta(side));
    }
};

template <class Schema>
void run_sides() {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        for (const i64 which : {0, 1}) {
            hgraph::wire<ReadSide<Schema>>(wiring, hgraph::wire<Publish<Schema>>(wiring, which), which);
        }
    });
}

/// Publishes `initial` to both sides, then `offers` one a cycle to the first and
/// their merged `changes` in the last of those cycles to the second. Both must
/// then hold `held`.
template <class Schema>
void check_batch(const Change<Schema>& initial, const std::vector<Change<Schema>>& offers,
                 const std::vector<Change<Schema>>& changes, std::string_view held) {
    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    in_order.given = {{initial}};
    merged.given = {{initial}};
    for (const auto& offer : offers) {
        in_order.given.push_back({offer});
        merged.given.emplace_back();
    }
    merged.given.back() = changes;
    run_sides<Schema>();
    REQUIRE(in_order.held.size() == in_order.given.size());
    REQUIRE(merged.held.size() == in_order.given.size());
    CHECK(in_order.held.back() == held);
    CHECK(merged.held.back() == held);
}

/// Whether two deltas of the form are published as their net change. Those of a
/// form published by its parts are not yet, a struct's, a tuple's or a list's
/// within a dictionary among them (#2026, #2586, #2757).
template <class Schema>
constexpr bool settled = !hglrt::keyed_detail::published_by_parts<Schema>::value;

/// Checks that the reader of `side` was woken, and `last_modified` moved, in the
/// cycles whose net change says something and in no other. `most` is how many
/// deltas a cycle is given.
template <class D>
void ticks_with_its_changes(const Side<D>& side, std::size_t most) {
    for (std::size_t cycle = 0; cycle < side.given.size(); ++cycle) {
        const auto& given = side.given[cycle];
        std::string offers = cycle == 0 ? "nothing" : side.held[cycle - 1];
        for (const D& change : given) {
            offers += "\n  " + text(change);
        }
        offers += "\nwoke with " + side.woke[cycle].value_or("nothing");
        CAPTURE(offers);
        REQUIRE(given.size() <= most);
        const bool ticks = !given.empty() && (side.changed[cycle] || names_a_value(given.back()));
        REQUIRE(side.woke[cycle].has_value() == ticks);
        REQUIRE(side.modified[cycle].value_or(ticks) == ticks);
    }
}

/// `batches` of up to six random offers, each batch merged as `conflate` merges
/// it. Half of them have some offered beside a candidate that is not taken. Of a
/// dictionary, a quarter remove a key and set it again with nothing in it.
template <class Schema>
void merges_as_in_order(int batches = 1500) {
    using D = Change<Schema>;
    Random random{std::mt19937{20'251'224}};
    auto& [in_order, merged] = sides<Schema>;
    in_order = merged = {};
    struct Batch {
        std::size_t last;
        std::string offers;
    };
    std::vector<Batch> ends;
    for (int batch = 0; batch < batches; ++batch) {
        Conflated<D, Schema> pending;
        std::string offers;
        const bool restores = random.restores<D>();
        const i64 key = random.below(3);
        const i64 count = restores ? 2 : 1 + random.below(6);
        const i64 candidate = random.one_in(2) ? random.below(count) : count;
        for (i64 offer = 0; offer < count; ++offer) {
            const D change = restores ? random.restore<D>(key, offer == 1) : random.make<D>();
            offers += "\n  " + text(change);
            if (offer == candidate) {
                pending.begin_cycle();
            }
            pending.push(D{change});
            in_order.given.push_back({change});
            merged.given.emplace_back();
        }
        pending.end_cycle();
        pending.begin_cycle();
        merged.given.back() = pending.take();
        CHECK(pending.empty());
        offers += "\nmerged";
        for (const D& change : merged.given.back()) {
            offers += "\n  " + text(change);
        }
        ends.push_back({merged.given.size() - 1, offers});
    }
    run_sides<Schema>();
    REQUIRE(in_order.held.size() == in_order.given.size());
    REQUIRE(merged.held.size() == merged.given.size());
    std::string before = "nothing";
    for (const auto& [last, offers] : ends) {
        CAPTURE(before);
        CAPTURE(offers);
        REQUIRE(merged.held[last] == in_order.held[last]);
        before = in_order.held[last];
    }
    // A wake for each net change, and for nothing else (CSVC-3, item 3; END-5).
    ticks_with_its_changes(in_order, 1);
    if constexpr (settled<Schema>) {
        ticks_with_its_changes(merged, 2);
    }
}

} // namespace hglrt_arrivals_test
