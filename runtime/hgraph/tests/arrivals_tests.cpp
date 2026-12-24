// Unit tests of the arrivals of a channel that a native adaptor serves
// (arrivals.h): which deltas join (CSVC-20, items 5 and 6), and what several
// merge into under `conflate` (CSVC-11). connector_tests.cpp has the connector
// over them.
//
// What `conflate` publishes is held against what the offers publish one by one:
// random offers of each form go to two outputs in one simulated run, in a
// cycle each to the one and merged in one evaluation to the other, and the two
// hold the same after each batch.
#include <hglrt/arrivals.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <optional>
#include <random>
#include <string>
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

namespace d_ {
struct Pair {
    std::optional<i64> a{};
    std::optional<i64> b{};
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
    friend bool operator==(const Deep&, const Deep&) = default;
};
} // namespace hglrt_arrivals_test::d_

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
struct hglrt::fields<t::Deep> {
    static constexpr auto members = std::tuple{&t::Deep::pair, &t::Deep::maybe, &t::Deep::note};
};
template <>
struct hglrt::fields<t::d_::Deep> {
    static constexpr auto members = std::tuple{&t::d_::Deep::pair, &t::d_::Deep::maybe, &t::d_::Deep::note};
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

namespace {

using hglrt::dict_delta;
using hglrt::i64;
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
using PairTS = hgraph::NativeTSB<t::Pair>;
using PairD = t::d_::Pair;
template <class C>
using Growing = TSL<C, hgraph::unbounded_tsl_size>;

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
        if constexpr (hglrt::detail::is_tuple<D>::value) {
            return std::tuple_size_v<D>;
        } else {
            return std::tuple_size_v<std::remove_cvref_t<decltype(hglrt::fields<D>::members)>>;
        }
    }()>{});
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
        std::string all = view.valid() ? "[" : "_[";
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

    i64 below(i64 bound) { return static_cast<i64>(bits() % static_cast<std::uint32_t>(bound)); }
    bool one_in(i64 count) { return below(count) == 0; }

    /// A delta that its form takes, whatever the result holds.
    template <class D>
    D make() {
        if constexpr (std::is_same_v<D, i64>) {
            return below(100);
        } else if constexpr (hglrt::detail::is_nullable_delta<D>::value) {
            return one_in(3) ? D{} : D{make<typename D::delta_type>()};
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
        } else if constexpr (requires(D change) { change.updated; }) {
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
            const auto fill = [&]<class Part>(std::optional<Part>& part) {
                if (one_in(2)) {
                    part = make<Part>();
                }
            };
            if constexpr (hglrt::detail::is_tuple<D>::value) {
                std::apply([&](auto&... part) { (fill(part), ...); }, made);
            } else {
                std::apply([&](const auto... member) { (fill(made.*member), ...); }, hglrt::fields<D>::members);
            }
            return made;
        }
    }
};

// ---- Two outputs ------------------------------------------------------------------

/// What an output is given in each cycle of a run, and what it held as the cycle
/// ended.
template <class D>
struct Side {
    std::vector<std::vector<D>> given;
    std::vector<std::string> held;
};
template <class Schema>
std::array<Side<Change<Schema>>, 2> sides;

/// Publishes what the side `which` is given, one cycle after another.
template <class Schema>
struct Publish {
    static constexpr auto name = "test::publish_side";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::Scalar<"which", i64> which, hgraph::DateTime now, hgraph::NodeScheduler scheduler,
                     hgraph::Out<Schema> out) {
        auto& side = sides<Schema>[static_cast<std::size_t>(which.value())];
        for (const Change<Schema>& change : side.given[side.held.size()]) {
            hglrt::publish_as_form(out, change, std::source_location::current());
        }
        side.held.push_back(held(out));
        if (side.held.size() < side.given.size()) {
            scheduler.schedule(now + std::chrono::microseconds{1});
        }
    }
};

/// Reads an output, as hgraph runs no node whose output nothing reads.
template <class Schema>
struct ReadSide {
    static constexpr auto name = "test::read_side";
    static void eval(hgraph::In<"side", Schema, hgraph::InputValidity::Unchecked>) {}
};

template <class Schema>
void run_sides() {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        for (const i64 which : {0, 1}) {
            hgraph::wire<ReadSide<Schema>>(wiring, hgraph::wire<Publish<Schema>>(wiring, which));
        }
    });
}

/// `batches` of up to six random offers, each batch merged as `conflate` merges
/// it. Half of them have some offered beside a candidate that is not taken.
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
        const i64 count = 1 + random.below(6);
        const i64 candidate = random.one_in(2) ? random.below(count) : count;
        for (i64 offer = 0; offer < count; ++offer) {
            const D change = random.make<D>();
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
}

/// What `conflate` publishes of `offers`, made before a cycle begins.
template <class Schema>
std::vector<Change<Schema>> conflated(std::vector<Change<Schema>> offers) {
    Conflated<Change<Schema>, Schema> pending;
    for (auto& offer : offers) {
        pending.push(std::move(offer));
    }
    pending.begin_cycle();
    return pending.take();
}

/// The arrivals that `offers`, all accepted before a cycle begins, leave.
template <class Schema>
std::vector<Change<Schema>> collapsed(std::vector<Change<Schema>> offers) {
    Arrivals<Change<Schema>, Schema> pending;
    for (auto& offer : offers) {
        pending.push(std::move(offer));
    }
    pending.begin_cycle();
    std::vector<Change<Schema>> all;
    while (pending.fixed() > 0) {
        all.push_back(pending.pop());
    }
    CHECK(pending.empty());
    return all;
}

using Book = TSD<str, Int>;
using BookD = dict_delta<str, i64>;
using Rows = Growing<Int>;
using RowsD = list_delta<list<i64>>;
using Pairs = TSD<i64, PairTS>;
using PairsD = Change<Pairs>;

} // namespace

TEST_SUITE("arrivals") {

// ---- Collapsing (CSVC-20) ------------------------------------------------------------

TEST_CASE("CSVC-20, item 5: a dictionary's deltas join where they name no key in common") {
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {{{"b", 2}}, {}}, {{{"a", 3}}, {}}}) ==
          std::vector<BookD>{{{{"a", 1}, {"b", 2}}, {}}, {{{"a", 3}}, {}}});
    // A key that either removes is named.
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {{}, {"b"}}, {{{"b", 3}}, {}}, {{}, {"a"}}, {{}, {"a"}}}) ==
          std::vector<BookD>{{{{"a", 1}}, {"b"}}, {{{"b", 3}}, {"a"}}, {{}, {"a"}}});
    // The fields within an entry are not compared.
    const PairsD a{{{1, PairD{.a = 1}}}, {}};
    const PairsD b{{{1, PairD{.b = 2}}}, {}};
    CHECK(collapsed<Pairs>({a, b}) == std::vector<PairsD>{a, b});
}

TEST_CASE("CSVC-20, item 5: a set's deltas join where they name no member in common") {
    using D = set_delta<str>;
    using Names = TSS<str>;
    CHECK(collapsed<Names>({{{"a"}, {}}, {{"b"}, {}}, {{}, {"c"}}}) == std::vector<D>{{{"a", "b"}, {"c"}}});
    const std::vector<D> apart{{{"a"}, {}}, {{}, {"a"}}, {{"a"}, {}}, {{"a"}, {}}};
    CHECK(collapsed<Names>(apart) == apart);
    const std::vector<D> removed{{{}, {"a"}}, {{}, {"a"}}};
    CHECK(collapsed<Names>(removed) == removed);
}

TEST_CASE("CSVC-20, item 5: a struct's deltas join where they name no field in common") {
    CHECK(collapsed<PairTS>({{.a = 1}, {.a = 1, .b = 2}, {.a = 3}, {.b = 4}}) ==
          std::vector<PairD>{{.a = 1}, {.a = 1, .b = 2}, {.a = 3, .b = 4}});
}

TEST_CASE("CSVC-20, item 5: a list's deltas join where they name no position in common") {
    CHECK(collapsed<Rows>({{.updated = {{0, 1}}}, {.updated = {{1, 2}}}, {.removed = {2}}}) ==
          std::vector<RowsD>{{.updated = {{0, 1}, {1, 2}}, .removed = {2}}});
    CHECK(collapsed<TSL<Int, 2>>({{.updated = {{0, 1}}}, {.updated = {{1, 2}}}}).size() == 1);
    // A `size_modified` names every position, so none that names one joins it.
    for (const std::vector<RowsD>& apart : std::vector<std::vector<RowsD>>{
             {{.updated = {{0, 1}}}, {.removed = {0}}},
             {{.updated = {{0, 1}}}, {.size_modified = 3}},
             {{.size_modified = 3}, {.removed = {0}}},
             {{.size_modified = 3}, {.size_modified = 3}},
         }) {
        CHECK(collapsed<Rows>(apart) == apart);
    }
}

TEST_CASE("CSVC-20, item 5: a delta that names nothing joins, and the arrival stands") {
    CHECK(collapsed<Book>({{{{"a", 1}}, {}}, {}}) == std::vector<BookD>{{{{"a", 1}}, {}}});
    CHECK(collapsed<Book>({{}, {}}) == std::vector<BookD>{{}});
    CHECK(collapsed<Rows>({{.size_modified = 3}, {}}) == std::vector<RowsD>{{.size_modified = 3}});
    CHECK(collapsed<Rows>({{}, {.size_modified = 3}}) == std::vector<RowsD>{{.size_modified = 3}});
    CHECK(collapsed<PairTS>({{}, {.a = 1}}) == std::vector<PairD>{{.a = 1}});
}

TEST_CASE("CSVC-20, item 5: a delta of any other type never joins") {
    using Whole = TS<hglrt::dict<i64, i64>>;
    CHECK(collapsed<Whole>({{{1, 1}}, {{2, 2}}}).size() == 2);
    // A `delta<set<str>>` is atomic, though it is a set's delta (TYPE-16b).
    CHECK(collapsed<TS<set_delta<str>>>({{{"a"}, {}}, {{"b"}, {}}}).size() == 2);
    // An atomic struct's delta is the struct.
    CHECK(collapsed<TS<t::Pair>>({{1, 2}, {3, 4}}).size() == 2);
    CHECK(collapsed<TS<Optional<i64>>>({i64{1}, {}}).size() == 2);
    CHECK(collapsed<TS<Optional<t::Pair>>>({PairD{.a = 1}, PairD{.b = 1}}).size() == 2);
    using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Int>>;
    CHECK(collapsed<Tuple>({{1, std::nullopt}, {std::nullopt, 2}}).size() == 2);
    Arrivals<i64> numbers;
    numbers.push(1);
    numbers.push(1);
    CHECK(numbers.size() == 2);
}

TEST_CASE("CSVC-20, item 6: nothing joins an arrival that was pending as the cycle under way began") {
    Arrivals<BookD, Book> pending;
    pending.push({{{"a", 1}}, {}});
    pending.begin_cycle();
    pending.push({{{"b", 2}}, {}});
    pending.push({{{"c", 3}}, {}});
    CHECK(pending.size() == 2);
    CHECK(pending.fixed() == 1);
    SUBCASE("the cycle takes it") {
        CHECK(pending.pop() == BookD{{{"a", 1}}, {}});
        pending.push({{{"a", 4}}, {}});
        pending.end_cycle();
        pending.begin_cycle();
        CHECK(pending.pop() == BookD{{{"a", 4}, {"b", 2}, {"c", 3}}, {}});
        CHECK(pending.empty());
    }
    SUBCASE("the cycle leaves it, the last pending") {
        Arrivals<BookD, Book> left;
        left.push({{{"a", 1}}, {}});
        left.begin_cycle();
        left.end_cycle();
        left.push({{{"b", 2}}, {}});
        CHECK(left.size() == 1);
    }
}

// ---- Merging (CSVC-11) ----------------------------------------------------------------

TEST_CASE("CSVC-11: offers merge conflict or none, the later winning") {
    CHECK(conflated<Book>({{{{"a", 1}}, {}}, {{{"b", 2}}, {}}, {{{"a", 3}}, {}}}) ==
          std::vector<BookD>{{{{"a", 3}, {"b", 2}}, {}}});
    CHECK(conflated<Book>({{{{"a", 1}}, {}}, {{}, {"a"}}}) == std::vector<BookD>{{{}, {"a"}}});
    CHECK(conflated<PairTS>({{.a = 1}, {.a = 1, .b = 2}, {.a = 3}, {.b = 4}}) ==
          std::vector<PairD>{{.a = 3, .b = 4}});
    CHECK(conflated<Pairs>({{{{1, PairD{.a = 1}}}, {}}, {{{1, PairD{.b = 2}}}, {}}}) ==
          std::vector<PairsD>{{{{1, PairD{.a = 1, .b = 2}}}, {}}});
    // One that names nothing is an arrival, and one offer is given as it was.
    CHECK(conflated<Book>({{}}) == std::vector<BookD>{{}});
    CHECK(conflated<Book>({{}, {}}) == std::vector<BookD>{{}});
    CHECK(conflated<Int>({1, 2, 3}) == std::vector<i64>{3});
    Conflated<bool> flags;
    flags.push(true);
    flags.begin_cycle();
    flags.push(false);
    flags.end_cycle();
    flags.begin_cycle();
    CHECK(flags.take() == std::vector<bool>{false});
}

TEST_CASE("CSVC-11: a key removed and set again with fewer fields is removed first") {
    CHECK(conflated<Pairs>({{{}, {1}}, {{{1, PairD{.a = 1}}}, {}}}) ==
          std::vector<PairsD>{{{}, {1}}, {{{1, PairD{.a = 1}}}, {}}});
}

TEST_CASE("CSVC-11: what is held grows with the parts named, and not with the offers") {
    Conflated<PairsD, Pairs> pending;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        pending.push({{{offer % 3, PairD{.a = offer}}}, {(offer + 1) % 3}});
    }
    pending.begin_cycle();
    const std::vector<PairsD> taken = pending.take();
    REQUIRE(taken.size() == 2);
    for (const PairsD& change : taken) {
        CHECK(change.updated.size() + change.removed.size() <= 3);
    }
    Conflated<RowsD, Rows> rows;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        rows.push({.updated = {{offer % 5, offer}}, .size_modified = 5});
        rows.push({.size_modified = -1});
    }
    rows.begin_cycle();
    CHECK(rows.take().size() <= 2);
}

TEST_CASE("CSVC-11, TYPE-16e: a list that drops a count from a size not known starts a step of its own") {
    CHECK(conflated<Rows>({{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 2}}}, {.updated = {{0, 3}}}}) ==
          std::vector<RowsD>{{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 3}}}});
    // The size is known once a delta has given one.
    CHECK(conflated<Rows>({{.size_modified = 3}, {.size_modified = -1}, {.updated = {{2, 5}}}}) ==
          std::vector<RowsD>{{.size_modified = 2}, {.updated = {{2, 5}}, .size_modified = 3}});
}

TEST_CASE("CSVC-11, TYPE-16f: a delta that no list can take merges with none, and fails where it is published") {
    using Two = TSL<Int, 2>;
    using TwoD = Change<Two>;
    for (const RowsD& wrong : std::vector<RowsD>{
             {.updated = {{-1, 1}}},
             {.removed = {-1}},
             {.updated = {{2, 1}}, .size_modified = 2},
         }) {
        const RowsD empty{.size_modified = 0};
        CHECK(conflated<Rows>({{.updated = {{0, 1}}}, wrong, empty, empty}) ==
              std::vector<RowsD>{{.updated = {{0, 1}}}, wrong, empty});
    }
    for (const TwoD& wrong : std::vector<TwoD>{
             {.updated = {{2, 1}}},
             {.removed = {2}},
             {.size_modified = 1},
         }) {
        CHECK(conflated<Two>({wrong, {.removed = {0}}}) == std::vector<TwoD>{wrong, {.removed = {0}}});
    }
    // Within an entry too.
    using Lists = TSD<i64, Two>;
    using ListsD = Change<Lists>;
    const ListsD wrong{{{1, TwoD{.updated = {{2, 1}}}}}, {}};
    const ListsD removed{{}, {1}};
    CHECK(conflated<Lists>({wrong, removed}) == std::vector<ListsD>{wrong, removed});
}

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order") {
    using Members = TSS<i64>;
    SUBCASE("a set") { merges_as_in_order<Members>(); }
    SUBCASE("a dictionary") { merges_as_in_order<TSD<i64, Int>>(); }
    SUBCASE("a dictionary of structs") { merges_as_in_order<Pairs>(); }
    SUBCASE("a dictionary of dictionaries") { merges_as_in_order<TSD<i64, TSD<i64, Int>>>(); }
    SUBCASE("a dictionary of dictionaries of structs") { merges_as_in_order<TSD<i64, Pairs>>(); }
    SUBCASE("a dictionary of sets") { merges_as_in_order<TSD<i64, Members>>(); }
    SUBCASE("a dictionary of lists") { merges_as_in_order<TSD<i64, Rows>>(); }
    SUBCASE("a dictionary of nullables") { merges_as_in_order<TSD<i64, TS<Optional<i64>>>>(); }
    SUBCASE("a struct") { merges_as_in_order<PairTS>(); }
    SUBCASE("a nullable struct") { merges_as_in_order<TS<Optional<t::Deep>>>(); }
    SUBCASE("a tuple") {
        merges_as_in_order<hgraph::UnNamedTSB<Field<"_0", TSD<i64, Int>>, Field<"_1", Rows>>>();
    }
    SUBCASE("a dictionary of tuples") {
        merges_as_in_order<
            TSD<i64, hgraph::UnNamedTSB<Field<"_0", TS<Optional<t::Pair>>>, Field<"_1", Rows>>>>();
    }
    SUBCASE("a list") { merges_as_in_order<Rows>(); }
    SUBCASE("a list of structs") { merges_as_in_order<Growing<PairTS>>(); }
    SUBCASE("a list of nullable structs") { merges_as_in_order<Growing<TS<Optional<t::Pair>>>>(); }
    SUBCASE("a list of lists") { merges_as_in_order<Growing<Rows>>(); }
    SUBCASE("a fixed list of dictionaries") { merges_as_in_order<TSL<TSD<i64, Int>, 3>>(); }
}

} // TEST_SUITE
