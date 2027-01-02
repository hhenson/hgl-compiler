// What `conflate` publishes of a nested dictionary (CSVC-11; arrivals_merging.h).
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

TEST_SUITE("arrivals") {

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order, of a nested dictionary") {
    SUBCASE("a dictionary of dictionaries") { merges_as_in_order<TSD<i64, TSD<i64, Int>>>(); }
    SUBCASE("a dictionary of dictionaries of structs") { merges_as_in_order<TSD<i64, Pairs>>(); }
    SUBCASE("a dictionary of lists") { merges_as_in_order<TSD<i64, Rows>>(); }
    SUBCASE("a dictionary of tuples") {
        merges_as_in_order<TSD<i64, hgraph::UnNamedTSB<Field<"_0", MaybePairTS>, Field<"_1", Rows>>>>();
    }
    SUBCASE("a dictionary of tuples of structs") {
        merges_as_in_order<TSD<i64, hgraph::UnNamedTSB<Field<"_0", PairTS>, Field<"_1", PairTS>>>>();
    }
    SUBCASE("a dictionary of fixed lists of structs") { merges_as_in_order<TSD<i64, TSL<PairTS, 3>>>(); }
    SUBCASE("a dictionary of nullable fixed lists") { merges_as_in_order<TSD<i64, hglrt::null_or<TSL<Int, 3>>>>(); }
    SUBCASE("a tuple of a tuple with a list") {
        using Inner = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
        merges_as_in_order<hgraph::UnNamedTSB<Field<"_0", Inner>, Field<"_1", Int>>>();
    }
    SUBCASE("a list of tuples with a list") {
        merges_as_in_order<Growing<hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>>>();
    }
}

TEST_CASE("CSVC-11, TIME-7: a nested key set and then left with no part in one batch stays (#5955)") {
    SUBCASE("a dictionary of dictionaries of structs") {
        using Nested = TSD<i64, Pairs>;
        using D = Change<Nested>;
        const auto given = [](const PairD& pair) { return D{{{1, Change<Pairs>{{{0, pair}}, {}}}}, {}}; };
        const D initial{{{1, Change<Pairs>{}}, {2, Change<Pairs>{}}}, {}};
        const D set = given({.a = 3});
        const D cleared = given({.removed_ = {str{"a"}}});
        check_merged<Nested>(initial, {set, cleared}, "{1:{0:(_ _)} 2:{}}");
        check_merged<Nested>(initial, {D{{}, {1}}, set, cleared}, "{1:{0:(_ _)} 2:{}}");
    }
    SUBCASE("a dictionary of tuples with a list") {
        using Tuple = hgraph::UnNamedTSB<Field<"_0", Int>, Field<"_1", Rows>>;
        using Keyed = TSD<i64, Tuple>;
        using D = Change<Keyed>;
        const auto rows = [](const Change<Rows>& change) {
            Change<Tuple> made;
            std::get<1>(made.updated) = change;
            return D{{{1, made}}, {}};
        };
        Change<Rows> sized;
        sized.size_modified = 2;
        Change<Rows> first;
        first.updated.emplace(0, 5);
        Change<Tuple> cleared;
        cleared.removed.insert(1);
        // The list has a value when it is removed, so its size goes too (TYPE-16h).
        check_merged<Keyed>(D{}, {D{{}, {1}}, rows(sized), rows(first), D{{{1, cleared}}, {}}}, "{1:(_ _[])}");
    }
    SUBCASE("a tuple's part given nothing after its removal") {
        using Tuple = hgraph::UnNamedTSB<Field<"_0", MaybePairTS>, Field<"_1", Int>>;
        using Keyed = TSD<i64, Tuple>;
        using D = Change<Keyed>;
        const auto part = [](const Change<MaybePairTS>& change) {
            Change<Tuple> made;
            std::get<0>(made.updated) = change;
            return D{{{1, made}}, {}};
        };
        Change<Tuple> cleared;
        cleared.removed.insert(0);
        const std::vector<D> offers{part(Change<MaybePairTS>{}), D{{{1, cleared}}, {}},
                                    part(Change<MaybePairTS>{PairD{}})};
        check_merged<Keyed>(D{}, offers, "{1:((_ _) _)}");
        check_merged<Keyed>(part(Change<MaybePairTS>{PairD{.a = 1}}), offers, "{1:((_ _) _)}");
    }
    SUBCASE("a fixed list's position given nothing after its removal") {
        using Row = TSL<PairTS, 2>;
        using Keyed = TSD<i64, Row>;
        using D = Change<Keyed>;
        const auto position = [](const PairD& pair) {
            Change<Row> made;
            made.updated.emplace(0, pair);
            return D{{{1, made}}, {}};
        };
        Change<Row> cleared;
        cleared.removed.insert(0);
        const std::vector<D> offers{position({.a = 1, .b = 2}), D{{{1, cleared}}, {}},
                                    position({.removed_ = {str{"a"}}})};
        check_merged<Keyed>(D{}, offers, "{1:_[(_ _) (_ _)]}");
    }
    SUBCASE("a fixed list's positions removed one at a time") {
        using Row = TSL<Int, 3>;
        using Keyed = TSD<i64, Row>;
        using D = Change<Keyed>;
        Change<Row> set;
        for (const i64 position : {0, 1, 2}) {
            set.updated.emplace(position, position + 4);
        }
        const D given{{{1, set}}, {}};
        std::vector<D> offers{given};
        for (const i64 position : {0, 1, 2}) {
            Change<Row> cleared;
            cleared.removed.insert(position);
            offers.push_back(D{{{1, cleared}}, {}});
        }
        check_merged<Keyed>(D{}, offers, "{1:_[_ _ _]}");
        check_merged<Keyed>(given, offers, "{1:_[_ _ _]}");
        offers.insert(offers.begin(), D{{}, {1}});
        check_merged<Keyed>(given, offers, "{1:_[_ _ _]}");
    }
    SUBCASE("a tuple's part removed, set again and left with nothing") {
        using Tuple = hgraph::UnNamedTSB<Field<"_0", PairTS>, Field<"_1", Int>>;
        using Keyed = TSD<i64, Tuple>;
        using D = Change<Keyed>;
        const auto part = [](const PairD& pair) {
            Change<Tuple> made;
            std::get<0>(made.updated) = pair;
            return D{{{1, made}}, {}};
        };
        Change<Tuple> cleared;
        cleared.removed.insert(0);
        // The field set before the part's removal does not come back with the key.
        std::vector<D> offers{part({.a = 1}), D{{{1, cleared}}, {}}, part({.b = 2}),
                              part({.removed_ = {str{"b"}}})};
        check_merged<Keyed>(D{}, offers, "{1:((_ _) _)}");
        check_merged<Keyed>(part({.a = 9, .b = 8}), offers, "{1:((_ _) _)}");
        // The part is removed with nothing left in it: what it had lost still adds the key.
        offers.push_back(D{{{1, cleared}}, {}});
        check_merged<Keyed>(D{}, offers, "{1:((_ _) _)}");
        check_merged<Keyed>(part({.a = 9, .b = 8}), offers, "{1:((_ _) _)}");
    }
    SUBCASE("a fixed list's position left with nothing and then removed") {
        using Row = TSL<PairTS, 2>;
        using Keyed = TSD<i64, Row>;
        using D = Change<Keyed>;
        const auto position = [](const PairD& pair) {
            Change<Row> made;
            made.updated.emplace(0, pair);
            return D{{{1, made}}, {}};
        };
        Change<Row> cleared;
        cleared.removed.insert(0);
        const std::vector<D> offers{position({.b = 2}), position({.removed_ = {str{"b"}}}), D{{{1, cleared}}, {}}};
        check_merged<Keyed>(D{}, offers, "{1:_[(_ _) (_ _)]}");
        check_merged<Keyed>(position({.a = 9, .b = 8}), offers, "{1:_[(_ _) (_ _)]}");
    }
    SUBCASE("a dictionary of nullable fixed lists (#6019)") {
        using Row = TSL<Int, 2>;
        using MaybeRow = hglrt::null_or<Row>;
        using Keyed = TSD<i64, MaybeRow>;
        using RowD = Change<Row>;
        using D = Change<Keyed>;
        const D set{{{1, Change<MaybeRow>{RowD{.updated = {{0, 7}}}}}}, {}};
        const D cleared{{{1, Change<MaybeRow>{RowD{.removed = {0}}}}}, {}};
        const D null_entry{{{1, Change<MaybeRow>{}}}, {}};
        check_merged<Keyed>(D{}, {set, cleared}, "{1:_[_ _]}");
        check_merged<Keyed>(null_entry, {set, cleared}, "{1:_[_ _]}");
        check_merged<Keyed>(set, {D{{}, {1}}, set, cleared}, "{1:_[_ _]}");
        check_merged<Keyed>(D{}, {null_entry, cleared}, "{1:null}");
    }
}

} // TEST_SUITE
