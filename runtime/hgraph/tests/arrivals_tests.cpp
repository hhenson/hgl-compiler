// Unit tests of the arrivals of a channel that a native adaptor serves
// (arrivals.h): which deltas join (CSVC-20, items 5 and 6), and what several
// merge into under `conflate` (CSVC-11). connector_tests.cpp has the connector
// over them, and the arrivals_merge tests hold what `conflate` publishes against
// what the offers publish one by one.
#include "arrivals_merging.h"

#include <limits>

using namespace hglrt_arrivals_test;

namespace hglrt_arrivals_test {
using FixedRows = TSL<Rows, 1>;

struct RowRecord {
    hglrt::schema_value_t<FixedRows> rows{};
};

struct RowRecordD {
    std::optional<Change<FixedRows>> rows{};
    set<str> removed_{};
    friend bool operator==(const RowRecordD&, const RowRecordD&) = default;
};
} // namespace hglrt_arrivals_test

template <>
struct hglrt::delta_of<t::RowRecord> {
    using type = t::RowRecordD;
};
template <>
struct hglrt::fields<t::RowRecord> {
    static constexpr auto members = std::tuple{&t::RowRecord::rows};
};
template <>
struct hglrt::fields<t::RowRecordD> {
    static constexpr auto members = std::tuple{&t::RowRecordD::rows};
};
template <>
struct hglrt::type_named<t::RowRecordD> {
    static constexpr std::string_view name = "delta<test::RowRecord>";
    static constexpr std::array<std::string_view, 1> fields{"rows"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::RowRecord> {
    using schema = NominalBundle<"test.arrivals", "RowRecord", false, BundleParents<>, BundleArguments<>,
                                 Field<"rows", ::hglrt::list_value<::hglrt::list_value<Int>, 1>>>;
    static constexpr auto members = ::hglrt::fields<t::RowRecord>::members;
};

namespace {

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
using RowsD = list_delta<list<i64>>;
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
    CHECK(collapsed<MaybePairTS>({PairD{.a = 1}, PairD{.b = 1}}).size() == 2);
    using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Int>>;
    CHECK(collapsed<Tuple>({{{1, std::nullopt}}, {{std::nullopt, 2}}}).size() == 2);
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

TEST_CASE("CSVC-11, TIME-7: a nullable's delta that sets no part of it leaves what an earlier offer said") {
    using MaybePair = MaybePairTS;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null{};
    const MaybePairD nothing{PairD{}};
    CHECK(conflated<MaybePair>({null, nothing}) == std::vector<MaybePairD>{null});
    CHECK(conflated<MaybePair>({nothing, nothing}) == std::vector<MaybePairD>{nothing});
    CHECK(conflated<MaybePair>({PairD{.a = 1}, nothing}) == std::vector<MaybePairD>{PairD{.a = 1}});
    CHECK(conflated<MaybePair>({nothing, null, PairD{.b = 2}}) == std::vector<MaybePairD>{null, PairD{.b = 2}});
    // So does that of a field within one.
    using MaybeDeep = hglrt::null_or<DeepTS>;
    using MaybeDeepD = Change<MaybeDeep>;
    const t::d_::Deep cleared{.pair = PairD{.a = 1}, .maybe = null, .note = std::nullopt};
    const t::d_::Deep empty{.pair = std::nullopt, .maybe = nothing, .note = std::nullopt};
    CHECK(conflated<MaybeDeep>({cleared, empty}) == std::vector<MaybeDeepD>{cleared});
}

TEST_CASE("CSVC-11, TYPE-9, TYPE-16: a merged partial delta after a null gives only the fields named") {
    using Schema = MaybePairTS;
    using D = Change<Schema>;
    const std::vector<D> offers{D{}, PairD{.a = 1}, PairD{.b = 2}};
    CHECK(conflated<Schema>({offers[0], offers[1]}) == std::vector<D>{D{}, offers[1]});
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{D{}, PairD{.a = 1, .b = 2}});
    check_batch<Schema>(D{PairD{.a = 5, .b = 6}}, offers, changes, "(1 2)");
    check_batch<Schema>(D{PairD{.a = 5, .b = 6}}, {offers[0], offers[1]}, {offers[0], offers[1]}, "(1 _)");
}

TEST_CASE("CSVC-11, TYPE-16: a batch of partial offers to a nullable is one delta of what they name") {
    using Schema = MaybePairTS;
    using D = Change<Schema>;
    std::vector<D> offers;
    for (i64 value = 3; value <= 100; ++value) {
        offers.emplace_back(PairD{.a = value});
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{PairD{.a = 100}});
    check_batch<Schema>(D{PairD{.a = 1, .b = 2}}, offers, changes, "(100 2)");
}

TEST_CASE("CSVC-11, TYPE-16: partial offers to a nullable within a nullable are one delta") {
    using Schema = hglrt::null_or<DeepTS>;
    using D = Change<Schema>;
    const D initial{t::d_::Deep{.pair = PairD{.a = 10, .b = 20},
                                .maybe = PairD{.a = 1, .b = 2},
                                .note = Change<TS<Optional<i64>>>{}}};
    const auto partial = [](i64 value) { return D{t::d_::Deep{.maybe = PairD{.a = value}}}; };
    std::vector<D> offers;
    for (i64 value = 3; value <= 100; ++value) {
        offers.push_back(partial(value));
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{partial(100)});
    check_batch<Schema>(initial, offers, changes, "((10 20) (100 2) null)");
}

TEST_CASE("CSVC-11, TYPE-16: a null keeps nothing of the offers before it") {
    using PairChange = Change<MaybePairTS>;
    const PairChange null{};
    const PairChange first{PairD{.a = 1}};
    const PairChange pair{PairD{.a = 5, .b = 6}};
    CHECK(conflated<MaybePairTS>({first, null}) == std::vector<PairChange>{null});
    CHECK(conflated<MaybePairTS>({first, null, pair}) == std::vector<PairChange>{null, pair});

    using Schema = hglrt::null_or<SidesTS>;
    using D = Change<Schema>;
    std::vector<D> offers;
    for (int turn = 0; turn < 50; ++turn) {
        for (const PairChange& change : {first, null, pair}) {
            offers.emplace_back(t::d_::Sides{.left = change});
        }
        for (const PairChange& change : {first, null, pair}) {
            offers.emplace_back(t::d_::Sides{.right = change});
        }
    }
    const auto changes = conflated<Schema>(offers);
    REQUIRE(changes == std::vector<D>{t::d_::Sides{.left = null, .right = null},
                                      t::d_::Sides{.left = pair, .right = pair}});
    check_batch<Schema>(D{t::d_::Sides{.left = pair, .right = pair}}, offers, changes, "((5 6) (5 6))");
    CHECK(conflated<Schema>({offers[0], offers[3], D{}}) == std::vector<D>{D{}});
}

TEST_CASE("CSVC-11, TYPE-16: partial offers after a key's removal give the fields they name") {
    using Keyed = TSD<i64, MaybePairTS>;
    using KeyedD = Change<Keyed>;
    const KeyedD removal{{}, {1}};
    const auto given = [](const PairD& pair) { return KeyedD{{{1, Change<MaybePairTS>{pair}}}, {}}; };
    const KeyedD whole = given({.a = 1, .b = 2});
    CHECK(conflated<Keyed>({removal, given({.a = 1}), given({.b = 2})}) == std::vector<KeyedD>{removal, whole});
    CHECK(conflated<Keyed>({removal, given({.b = 2})}) == std::vector<KeyedD>{removal, given({.b = 2})});
}

TEST_CASE("CSVC-11, TYPE-9: a partial offer to an absent nullable is valid, and may be removed again") {
    using PairChange = Change<MaybePairTS>;
    const PairChange partial{PairD{.a = 1}};
    const PairChange whole{PairD{.a = 5, .b = 6}};
    SUBCASE("a dictionary's key") {
        using Keyed = TSD<i64, MaybePairTS>;
        using D = Change<Keyed>;
        const D initial{{{0, whole}}, {}};
        const D update{{{1, partial}}, {}};
        const D removal{{}, {1}};
        check_batch<Keyed>(initial, {update}, conflated<Keyed>({update}), "{0:(5 6) 1:(1 _)}");
        const auto changes = conflated<Keyed>({update, removal});
        CHECK(changes == std::vector<D>{removal});
        check_batch<Keyed>(initial, {update, removal}, changes, "{0:(5 6)}");
    }
    SUBCASE("a fixed list's position") {
        using Row = TSL<MaybePairTS, 2>;
        using D = Change<Row>;
        D initial;
        initial.updated.emplace(0, whole);
        D update;
        update.updated.emplace(1, partial);
        D removal;
        removal.removed.insert(1);
        check_batch<Row>(initial, {update}, conflated<Row>({update}), "[(5 6) (1 _)]");
        const auto changes = conflated<Row>({update, removal});
        CHECK(changes == std::vector<D>{removal});
        check_batch<Row>(initial, {update, removal}, changes, "[(5 6) (_ _)]");
    }
    SUBCASE("a growing list's position") {
        using Row = Growing<MaybePairTS>;
        using D = Change<Row>;
        D initial;
        initial.updated.emplace(0, whole);
        D update;
        update.updated.emplace(1, partial);
        D removal;
        removal.removed.insert(1);
        // The update also grows the list, which the removal leaves as it is (TYPE-16e).
        const auto changes = conflated<Row>({update, removal});
        CHECK(changes == std::vector<D>{update, removal});
        check_batch<Row>(initial, {update, removal}, changes, "[(5 6) (_ _)]");
    }
    SUBCASE("a struct's field") {
        using D = Change<SidesTS>;
        const D initial{.right = whole};
        const D update{.left = partial};
        const D removal{.removed_ = {str{"left"}}};
        check_batch<SidesTS>(initial, {update}, conflated<SidesTS>({update}), "((1 _) (5 6))");
        const auto changes = conflated<SidesTS>({update, removal});
        CHECK(changes == std::vector<D>{removal});
        check_batch<SidesTS>(initial, {update, removal}, changes, "((_ _) (5 6))");
    }
}

TEST_CASE("CSVC-11: partial offers to nullables and their removals hold no more than the parts named") {
    using Keyed = TSD<i64, MaybePairTS>;
    using Row = Growing<MaybePairTS>;
    const auto partial = [](i64 value) { return Change<MaybePairTS>{PairD{.a = value}}; };
    Conflated<Change<Keyed>, Keyed> keys;
    Conflated<Change<Row>, Row> positions;
    Conflated<Change<SidesTS>, SidesTS> fields;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        keys.push({{{offer % 3, partial(offer)}}, {(offer + 1) % 3}});
        Change<Row> row;
        row.updated.emplace(offer % 3, partial(offer));
        row.removed.insert((offer + 1) % 3);
        positions.push(std::move(row));
        if (offer % 2 == 0) {
            fields.push({.left = partial(offer), .removed_ = {str{"right"}}});
        } else {
            fields.push({.right = partial(offer), .removed_ = {str{"left"}}});
        }
    }
    const auto bounded = [](auto& pending) {
        pending.begin_cycle();
        const auto taken = pending.take();
        CHECK(taken.size() <= 2);
        for (const auto& change : taken) {
            if constexpr (requires { change.updated; }) {
                CHECK(change.updated.size() + change.removed.size() <= 3);
            }
        }
    };
    bounded(keys);
    bounded(positions);
    bounded(fields);
}

TEST_CASE("CSVC-11, TYPE-16i: a removal from a nullable that an offer set is a step of its own") {
    using D = Change<MaybePairTS>;
    const D null{};
    const D given{PairD{.a = 1, .b = 2}};
    const D one{PairD{.a = 1}};
    const D removal{PairD{.removed_ = {str{"a"}}}};
    CHECK(conflated<MaybePairTS>({given, removal}) == std::vector<D>{given, removal});
    CHECK(conflated<MaybePairTS>({removal, given}) == std::vector<D>{removal, given});
    CHECK(conflated<MaybePairTS>({given, removal, null}) == std::vector<D>{given, null});
    // A null has nothing to lose (TYPE-16h).
    CHECK(conflated<MaybePairTS>({null, removal}) == std::vector<D>{null});
    // Its only field gone, it has no value, and is no null.
    const auto changes = conflated<MaybePairTS>({null, one, removal});
    CHECK(changes == std::vector<D>{null, one, removal});
    check_batch<MaybePairTS>(given, {null, one, removal}, changes, "(_ _)");
    check_batch<MaybePairTS>(null, {one, removal}, conflated<MaybePairTS>({one, removal}), "(_ _)");
}

TEST_CASE("CSVC-11, TIME-7, TYPE-16: a removal or emptying resize from a nullable list is a step of its own (#6019)") {
    SUBCASE("a fixed list") {
        using Row = TSL<Int, 2>;
        using MaybeRow = hglrt::null_or<Row>;
        using RowD = Change<Row>;
        using D = Change<MaybeRow>;
        const D null{};
        const D set{RowD{.updated = {{0, 7}}}};
        const D remove{RowD{.removed = {0}}};
        const D empty{RowD{}};
        const D both{RowD{.updated = {{0, 1}, {1, 2}}}};
        const D bad{RowD{.removed = {2}}};
        CHECK(conflated<MaybeRow>({set, remove}) == std::vector<D>{set, remove});
        // A null has nothing to lose and stays on an empty or removal-only delta (TIME-7, TYPE-16h).
        CHECK(conflated<MaybeRow>({null, remove}) == std::vector<D>{null});
        CHECK(conflated<MaybeRow>({null, empty}) == std::vector<D>{null});
        // Invalid removals still survive conflation for publication to report (TYPE-16f).
        CHECK(conflated<MaybeRow>({null, bad}) == std::vector<D>{null, bad});
        const auto changes = conflated<MaybeRow>({null, set, remove});
        CHECK(changes == std::vector<D>{null, set, remove});
        check_batch<MaybeRow>(both, {null, set, remove}, changes, "_[_ _]");
        check_merged<MaybeRow>(null, {set, remove}, "_[_ _]");
        // Repeated removal-only offers merge into one step, alone and after a write (CSVC-11).
        const D remove_second{RowD{.removed = {1}}};
        const D remove_both{RowD{.removed = {0, 1}}};
        std::vector<D> repeated_removals(10'000, remove);
        CHECK(conflated<MaybeRow>(repeated_removals) == std::vector<D>{remove});
        std::vector<D> alternating_removals;
        for (int i = 0; i < 1'000; ++i) {
            alternating_removals.push_back(i % 2 == 0 ? remove : remove_second);
        }
        CHECK(conflated<MaybeRow>(alternating_removals) == std::vector<D>{remove_both});
        alternating_removals.insert(alternating_removals.begin(), set);
        CHECK(conflated<MaybeRow>(alternating_removals) == std::vector<D>{set, remove_both});
    }
    SUBCASE("an empty fixed list") {
        using Zero = TSL<Int, 0>;
        using MaybeZero = hglrt::null_or<Zero>;
        using D = Change<MaybeZero>;
        const D null{};
        const D empty{Change<Zero>{}};
        CHECK(conflated<MaybeZero>({null, empty}) == std::vector<D>{null, empty});
        check_merged<MaybeZero>(null, {empty}, "[]");
    }
    SUBCASE("a fixed list of structs") {
        using Row = TSL<PairTS, 2>;
        using MaybeRow = hglrt::null_or<Row>;
        using RowD = Change<Row>;
        using D = Change<MaybeRow>;
        const D null{};
        const D set{RowD{.updated = {{0, PairD{.a = 7}}}}};
        const D remove_field{RowD{.updated = {{0, PairD{.removed_ = {str{"a"}}}}}}};
        const D empty_field{RowD{.updated = {{0, PairD{}}}}};
        CHECK(conflated<MaybeRow>({set, remove_field}) == std::vector<D>{set, remove_field});
        CHECK(conflated<MaybeRow>({null, empty_field}) == std::vector<D>{null});
        check_merged<MaybeRow>(null, {set, remove_field}, "_[(_ _) (_ _)]");
    }
    SUBCASE("a fixed list of growing lists") {
        using Nested = TSL<Rows, 2>;
        using MaybeNested = hglrt::null_or<Nested>;
        using NestedD = Change<Nested>;
        using D = Change<MaybeNested>;
        const D null{};
        const D remove_first{NestedD{.removed = {0}}};
        const D remove_second{NestedD{.removed = {1}}};
        const D remove_both{NestedD{.removed = {0, 1}}};
        std::vector<D> repeated_removals;
        for (int i = 0; i < 1'000; ++i) {
            repeated_removals.push_back(i % 2 == 0 ? remove_first : remove_second);
        }
        CHECK(conflated<MaybeNested>(std::move(repeated_removals)) == std::vector<D>{remove_both});
        const D set_inner{NestedD{.updated = {{0, RowsD{.updated = {{1, 7}}}}}}};
        const D shrink_inner{NestedD{.updated = {{0, RowsD{.size_modified = 1}}}}};
        CHECK(conflated<MaybeNested>({set_inner, shrink_inner}) == std::vector<D>{set_inner, shrink_inner});
        check_merged<MaybeNested>(null, {set_inner, shrink_inner}, "_[_[_] _[]]");
    }
    SUBCASE("a tuple holding a fixed list") {
        using Row = TSL<Int, 2>;
        using Tuple = hgraph::UnNamedTSB<Field<"_0", Row>>;
        using MaybeTuple = hglrt::null_or<Tuple>;
        using RowD = Change<Row>;
        using TupleD = Change<Tuple>;
        using D = Change<MaybeTuple>;
        const D null{};
        const D set{TupleD{{RowD{.updated = {{0, 7}}}}}};
        const D remove{TupleD{{RowD{.removed = {0}}}}};
        CHECK(conflated<MaybeTuple>({set, remove}) == std::vector<D>{set, remove});
        check_merged<MaybeTuple>(null, {set, remove}, "(_[_ _])");
    }
    SUBCASE("a growing list") {
        using MaybeRows = hglrt::null_or<Rows>;
        using D = Change<MaybeRows>;
        const D null{};
        const D sized_set{RowsD{.updated = {{0, 7}}, .size_modified = 1}};
        const D remove{RowsD{.removed = {0}}};
        CHECK(conflated<MaybeRows>({sized_set, remove}) == std::vector<D>{sized_set, remove});
        check_merged<MaybeRows>(null, {sized_set, remove}, "_[_]");
        // Shrinking to a positive length that drops the only valid element leaves an invalid list.
        const D second{RowsD{.updated = {{1, 7}}}};
        const D shrink{RowsD{.size_modified = 1}};
        CHECK(conflated<MaybeRows>({second, shrink}) == std::vector<D>{second, shrink});
        check_merged<MaybeRows>(null, {second, shrink}, "_[_]");
        // Growing from an empty list that cleared null leaves an invalid list.
        const D empty{RowsD{}};
        const D zero{RowsD{.size_modified = 0}};
        check_merged<MaybeRows>(null, {empty, shrink}, "_[_]");
        check_merged<MaybeRows>(sized_set, {null, zero, shrink}, "_[_]");
        // Repeated removal-only offers and unknown-size drops share one step (CSVC-11, TYPE-16e.3).
        const D remove_second{RowsD{.removed = {1}}};
        const D remove_both{RowsD{.removed = {0, 1}}};
        std::vector<D> repeated_removals;
        std::vector<D> repeated_drops;
        for (int i = 0; i < 1'000; ++i) {
            repeated_removals.push_back(i % 2 == 0 ? remove : remove_second);
            repeated_drops.emplace_back(RowsD{.size_modified = -1});
        }
        CHECK(conflated<MaybeRows>(std::move(repeated_removals)) == std::vector<D>{remove_both});
        CHECK(conflated<MaybeRows>(std::move(repeated_drops)) == std::vector<D>{D{RowsD{.size_modified = -1'000}}});
        // Repeated distinct-position writes, value-bearing resizes and non-giving resizes stay in one step.
        std::vector<D> distinct_writes;
        std::vector<D> distinct_sized_writes;
        std::vector<D> resizes;
        for (i64 value = 0; value < 2'000; ++value) {
            distinct_writes.emplace_back(RowsD{.updated = {{value, value}}});
            distinct_sized_writes.emplace_back(RowsD{.updated = {{value, value}}, .size_modified = 2'000});
            resizes.emplace_back(RowsD{.size_modified = 1 + (value % 3)});
        }
        const auto merged_writes = conflated<MaybeRows>(std::move(distinct_writes));
        REQUIRE(merged_writes.size() == 1);
        CHECK(merged_writes.front().value->updated.size() == 2'000);
        const auto merged_sized = conflated<MaybeRows>(std::move(distinct_sized_writes));
        REQUIRE(merged_sized.size() == 1);
        CHECK(merged_sized.front().value->updated.size() == 2'000);
        // CSVC-11, TIME-7h, TYPE-16e: all 2,000 positive resizes merge into one Merging step
        // (least size 1, final size 1 + 1999 % 3 = 2), whose take() emits two deltas:
        // `before` (size_modified: 1) drops any pre-existing values at positions >= 1, and
        // `after` (size_modified: 2) regrows position 1 as an invalid gap. A single
        // `size_modified: 2` would keep an earlier value at position 1 (turning [10, 20, 30]
        // into [10, 20] instead of [10, _], and leaving [_, 20] valid instead of invalid).
        hglrt::channels::detail::Merging<D, MaybeRows> merged_resizes;
        for (const D& offer : resizes) {
            merged_resizes.merge(D{offer});
        }
        CHECK(merged_resizes.size() == 1);
        const std::vector<D> expected_resizes{D{RowsD{.size_modified = 1}}, D{RowsD{.size_modified = 2}}};
        CHECK(merged_resizes.take() == expected_resizes);
        const std::vector<D> resize_cycle{D{RowsD{.size_modified = 1}}, D{RowsD{.size_modified = 2}},
                                          D{RowsD{.size_modified = 3}}, D{RowsD{.size_modified = 1}},
                                          D{RowsD{.size_modified = 2}}};
        const D three{RowsD{.updated = {{0, 10}, {1, 20}, {2, 30}}, .size_modified = 3}};
        const D second_only{RowsD{.updated = {{1, 20}}, .size_modified = 2}};
        check_batch<MaybeRows>(three, resize_cycle, expected_resizes, "[10 _]");
        check_batch<MaybeRows>(second_only, resize_cycle, expected_resizes, "_[_ _]");
        check_batch<MaybeRows>(null, resize_cycle, expected_resizes, "null");
        check_batch<MaybeRows>(zero, resize_cycle, expected_resizes, "_[_ _]");
        // Ending at the minimum size reached (least == size == 1) needs only one delta.
        resizes.emplace_back(RowsD{.size_modified = 1});
        CHECK(conflated<MaybeRows>(std::move(resizes)) == std::vector<D>{D{RowsD{.size_modified = 1}}});
    }
    SUBCASE("a tuple holding a growing list") {
        using Tuple = hgraph::UnNamedTSB<Field<"_0", Rows>>;
        using MaybeTuple = hglrt::null_or<Tuple>;
        using TupleD = Change<Tuple>;
        using D = Change<MaybeTuple>;
        const D null{};
        const D empty_list{TupleD{{RowsD{}}}};
        const D remove_pos{TupleD{{RowsD{.removed = {0}}}}};
        const D remove_field{TupleD{{}, {0}}};
        // An empty list delta clears null; removing the tuple field then leaves it invalid (CSVC-11, TIME-7).
        CHECK(conflated<MaybeTuple>({null, empty_list, remove_field}).size() == 3);
        check_merged<MaybeTuple>(null, {empty_list, remove_field}, "(_[])");
        check_merged<MaybeTuple>(D{TupleD{{RowsD{.updated = {{0, 1}}}}}}, {null, empty_list, remove_field}, "(_[])");
        check_merged<MaybeTuple>(D{TupleD{{RowsD{.updated = {{0, 1}}}}}}, {null, remove_pos, remove_field}, "(_[])");
    }
    SUBCASE("a growing list of structs grown with an empty update or populated sparsely") {
        using PairRows = Growing<PairTS>;
        using MaybePairRows = hglrt::null_or<PairRows>;
        using PairRowsD = Change<PairRows>;
        using D = Change<MaybePairRows>;
        const D null{};
        const D empty{PairRowsD{}};
        const D empty_update{PairRowsD{.updated = {{0, PairD{}}}}};
        CHECK(conflated<MaybePairRows>({empty, empty_update}) == std::vector<D>{empty, empty_update});
        check_merged<MaybePairRows>(null, {empty, empty_update}, "_[(_ _)]");
        // Sparse empty struct updates after a positive resize merge in one step without rescanning.
        std::vector<D> sparse_empty;
        sparse_empty.emplace_back(PairRowsD{.size_modified = 2'000});
        for (i64 index = 0; index < 2'000; ++index) {
            sparse_empty.emplace_back(PairRowsD{.updated = {{index, PairD{}}}});
        }
        const auto merged_empty = conflated<MaybePairRows>(std::move(sparse_empty));
        REQUIRE(merged_empty.size() == 1);
        CHECK(merged_empty.front().value->updated.size() == 2'000);
        // Same when one position holds a value and the remaining distinct positions receive empty updates.
        std::vector<D> sparse_mixed;
        sparse_mixed.emplace_back(PairRowsD{.updated = {{0, PairD{.a = 1}}}, .size_modified = 2'000});
        for (i64 index = 1; index < 2'000; ++index) {
            sparse_mixed.emplace_back(PairRowsD{.updated = {{index, PairD{}}}});
        }
        const auto merged_mixed = conflated<MaybePairRows>(std::move(sparse_mixed));
        REQUIRE(merged_mixed.size() == 1);
        CHECK(merged_mixed.front().value->updated.size() == 2'000);
    }
}

TEST_CASE("CSVC-11: a field set and removed over and over holds one delta more, which adds the key (#5955)") {
    using D = Change<Pairs>;
    const auto given = [](const PairD& pair) { return D{{{1, pair}}, {}}; };
    const D cleared = given({.removed_ = {str{"a"}}});
    std::vector<D> offers;
    for (i64 value = 0; value < 1'000; ++value) {
        offers.push_back(given({.a = value}));
        offers.push_back(cleared);
    }
    CHECK(conflated<Pairs>(offers) == std::vector<D>{given({.a = 999}), cleared});
    offers.push_back(given({.b = 1}));
    CHECK(conflated<Pairs>(offers) == std::vector<D>{given({.b = 1, .removed_ = {str{"a"}}})});
}

TEST_CASE("CSVC-11, TYPE-16i.4–5: invalid removals survive conflation for publication to report") {
    const PairD bad_field{.removed_ = {str{"missing"}}};
    const PairD given{.a = 1};
    CHECK(conflated<PairTS>({bad_field, given}) == std::vector<PairD>{bad_field, given});

    using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Int>>;
    using TupleD = Change<Tuple>;
    const TupleD bad_position{{}, {2}};
    const TupleD update{{i64{1}, std::nullopt}};
    CHECK(conflated<Tuple>({update, update}) == std::vector<TupleD>{update});
    const auto taken = conflated<Tuple>({bad_position, update});
    REQUIRE(taken == std::vector<TupleD>{bad_position, update});
    try {
        hglrt::detail::check_removed(taken.front(), std::source_location::current());
        FAIL("expected publication's removal check to reject the position");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == "value.index_out_of_range");
    }

    // The parent must check its child even though the tuple's own children are scalars.
    using Nested = hgraph::UnNamedTSB<Field<"_0", Tuple>>;
    using NestedD = Change<Nested>;
    const NestedD bad_child{{bad_position}};
    const NestedD update_child{{update}};
    CHECK(conflated<Nested>({update_child, bad_child, update_child}) ==
          std::vector<NestedD>{update_child, bad_child, update_child});
    CHECK(conflated<hgraph::UnNamedTSB<>>({{}, {}}) == std::vector<std::tuple<>>{{}});

    using MaybePair = MaybePairTS;
    using MaybePairD = Change<MaybePair>;
    const MaybePairD null_pair{};
    const MaybePairD remove_field{bad_field};
    CHECK(conflated<MaybePair>({null_pair, remove_field}) == std::vector<MaybePairD>{null_pair, remove_field});

    using MaybeDeep = hglrt::null_or<DeepTS>;
    using MaybeDeepD = Change<MaybeDeep>;
    const MaybeDeepD null_deep{};
    const MaybeDeepD remove_nested_field{t::d_::Deep{.pair = bad_field}};
    CHECK(conflated<MaybeDeep>({null_deep, remove_nested_field}) ==
          std::vector<MaybeDeepD>{null_deep, remove_nested_field});

    using MaybeTuple = hglrt::null_or<hgraph::UnNamedTSB<Field<"0", Int>, Field<"1", Int>>>;
    using MaybeTupleD = Change<MaybeTuple>;
    const MaybeTupleD null_tuple{};
    const MaybeTupleD remove_position{MaybeTupleD::delta_type{{}, {2}}};
    CHECK(conflated<MaybeTuple>({null_tuple, remove_position}) ==
          std::vector<MaybeTupleD>{null_tuple, remove_position});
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

TEST_CASE("CSVC-11, TYPE-16e.3: consecutive drops from an unknown size occupy one step") {
    hglrt::channels::detail::Merging<RowsD, Rows> pending;
    for (i64 offer = 0; offer < 86'400; ++offer) {
        pending.merge({.size_modified = -1});
    }
    CHECK(pending.size() == 1);
    CHECK(pending.take() == std::vector<RowsD>{{.size_modified = -86'400}});

    constexpr i64 least = std::numeric_limits<i64>::min();
    CHECK(conflated<Rows>({{.size_modified = -2}, {.size_modified = least + 1}, {.size_modified = -1}}) ==
          std::vector<RowsD>{{.size_modified = least}});
    // TYPE-16f: a position must be checked at the size of its own step.
    const RowsD mixed{.updated = {{1, 7}}, .size_modified = -1};
    const RowsD drop{.size_modified = -2};
    CHECK(conflated<Rows>({drop, mixed, drop}) == std::vector<RowsD>{drop, mixed, drop});
}

TEST_CASE("CSVC-11, TYPE-16e: a list that drops a count from a size not known starts a step of its own") {
    CHECK(conflated<Rows>({{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 2}}}, {.updated = {{0, 3}}}}) ==
          std::vector<RowsD>{{.updated = {{0, 1}}}, {.size_modified = -1}, {.updated = {{0, 3}}}});
    // The size is known once a delta has given one.
    CHECK(conflated<Rows>({{.size_modified = 3}, {.size_modified = -1}, {.updated = {{2, 5}}}}) ==
          std::vector<RowsD>{{.size_modified = 2}, {.updated = {{2, 5}}, .size_modified = 3}});
}

TEST_CASE("CSVC-11, TYPE-16h: a removed list keeps its size where it had no value, which a step of its own finds") {
    using Listed = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
    using ListedD = Change<Listed>;
    ListedD removal;
    removal.removed = {0};
    const auto rows = [](RowsD change) {
        ListedD made;
        std::get<0>(made.updated) = std::move(change);
        return made;
    };
    const ListedD sized = rows({.size_modified = 1});
    const ListedD valued = rows({.updated = {{0, 7}}});
    const ListedD empty = rows({.size_modified = 0});
    // Not known to have a value, so not known to lose its size.
    CHECK(conflated<Listed>({sized, removal}) == std::vector<ListedD>{sized, removal});
    CHECK(conflated<Listed>({removal, valued}) == std::vector<ListedD>{removal, valued});
    CHECK(conflated<Listed>({removal, removal}) == std::vector<ListedD>{removal});
    // Known: the list is left with no position, whatever it held.
    CHECK(conflated<Listed>({valued, removal}) == std::vector<ListedD>{empty, removal});
    CHECK(conflated<Listed>({valued, removal, sized}) == std::vector<ListedD>{empty, sized});
    // So what is held does not grow with the offers that give it and remove it.
    Conflated<ListedD, Listed> pending;
    for (i64 offer = 0; offer < 10'000; ++offer) {
        pending.push(ListedD{valued});
        pending.push(ListedD{removal});
    }
    pending.begin_cycle();
    CHECK(pending.take() == std::vector<ListedD>{empty, removal});
}

TEST_CASE("CSVC-11, TYPE-16h.6: a list removal sees the value left by earlier offers") {
    using Nested = Growing<Rows>;
    using NestedD = Change<Nested>;
    const NestedD size_only{.updated = {{0, RowsD{.size_modified = 2}}}};
    const NestedD remove_row{.removed = {0}};
    const NestedD update_row{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};
    const std::vector<NestedD> offers{size_only, remove_row, update_row, remove_row};
    CHECK(conflated<Nested>(offers) == offers);

    using Listed = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
    using Fixed = TSL<Listed, 2>;
    using FixedD = Change<Fixed>;
    Change<Listed> clear_scalar;
    clear_scalar.removed = {1};
    const FixedD clear_field{.updated = {{0, clear_scalar}}};
    const FixedD remove_tuple{.removed = {0}};
    const std::vector<FixedD> nested_offers{clear_field, remove_tuple};
    CHECK(conflated<Fixed>(nested_offers) == nested_offers);
}

TEST_CASE("CSVC-11, TYPE-16h.6: repeated removals of a row share one publication step") {
    using Fixed = TSL<Rows, 1>;
    using D = Change<Fixed>;
    const D remove{.removed = {0}};
    const D update{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};

    Conflated<D, Fixed> pending;
    for (int i = 0; i < 10'000; ++i) {
        pending.push(D{remove});
    }
    pending.push(D{update});
    for (int i = 0; i < 10'000; ++i) {
        pending.push(D{remove});
    }
    pending.begin_cycle();
    CHECK(pending.take() == std::vector<D>{remove, update, remove});
}

TEST_CASE("CSVC-11, TYPE-16h.6: alternating row removals share a step until an offer changes the list") {
    using Fixed = TSL<Rows, 2>;
    using D = Change<Fixed>;
    const D first{.removed = {0}};
    const D second{.removed = {1}};
    const D both{.removed = {0, 1}};
    const D update{.updated = {{0, RowsD{.updated = {{0, 7}}}}}};
    std::vector<D> offers;
    for (int i = 0; i < 10'000; ++i) {
        offers.push_back(i % 2 == 0 ? first : second);
    }
    offers.push_back(update);
    offers.push_back(second);
    offers.push_back(first);
    CHECK(conflated<Fixed>(std::move(offers)) == std::vector<D>{both, update, both});

    for (const D& malformed : {D{.removed = {-1}}, D{.removed = {2}}}) {
        CHECK(conflated<Fixed>({first, malformed, second}) == std::vector<D>{first, malformed, second});
    }

    using Nested = Growing<Rows>;
    using NestedD = Change<Nested>;
    const NestedD remove_first{.removed = {0}};
    const NestedD remove_second{.removed = {1}};
    const NestedD shrink{.size_modified = 1};
    CHECK(conflated<Nested>({remove_first, shrink, remove_second}) ==
          std::vector<NestedD>{remove_first, shrink, remove_second});
}

TEST_CASE("CSVC-11, TYPE-16h.6: repeated row removals share a step inside structs, tuples and dictionaries") {
    using D = Change<FixedRows>;
    const auto check = []<class Schema>(const auto& wrap) {
        using OuterD = Change<Schema>;
        const OuterD remove = wrap(D{.removed = {0}});
        const OuterD update = wrap(D{.updated = {{0, RowsD{.updated = {{0, 7}}}}}});
        const OuterD resize = wrap(D{.updated = {{0, RowsD{.size_modified = 2}}}});
        const OuterD malformed = wrap(D{.removed = {1}});

        std::vector<OuterD> offers(10'000, remove);
        for (const OuterD& intervening : {update, resize, malformed}) {
            offers.push_back(intervening);
            offers.insert(offers.end(), 10'000, remove);
        }
        CHECK(conflated<Schema>(std::move(offers)) ==
              std::vector<OuterD>{remove, update, remove, resize, remove, malformed, remove});
        CHECK(conflated<Schema>({malformed, malformed}) == std::vector<OuterD>{malformed, malformed});
    };

    using Record = hgraph::NativeTSB<RowRecord>;
    check.template operator()<Record>([](D rows) { return RowRecordD{.rows = std::move(rows)}; });
    using Tuple = hgraph::UnNamedTSB<Field<"_0", FixedRows>>;
    check.template operator()<Tuple>([](D rows) {
        Change<Tuple> change;
        std::get<0>(change.updated) = std::move(rows);
        return change;
    });
    using Keyed = TSD<i64, Record>;
    check.template operator()<Keyed>([](D rows) {
        return Change<Keyed>{{{1, RowRecordD{.rows = std::move(rows)}}}, {}};
    });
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

} // TEST_SUITE
