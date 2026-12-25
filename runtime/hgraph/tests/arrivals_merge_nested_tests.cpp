// What `conflate` publishes of a nested dictionary (CSVC-11; arrivals_merging.h).
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

TEST_SUITE("arrivals") {

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order, of a nested dictionary") {
    SUBCASE("a dictionary of dictionaries") { merges_as_in_order<TSD<i64, TSD<i64, Int>>>(); }
    SUBCASE("a dictionary of dictionaries of structs") { merges_as_in_order<TSD<i64, Pairs>>(); }
    SUBCASE("a dictionary of lists") { merges_as_in_order<TSD<i64, Rows>>(); }
    SUBCASE("a dictionary of tuples") {
        merges_as_in_order<TSD<i64, hgraph::UnNamedTSB<Field<"_0", TS<Optional<t::Pair>>>, Field<"_1", Rows>>>>();
    }
    SUBCASE("a tuple of a tuple with a list") {
        using Inner = hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>;
        merges_as_in_order<hgraph::UnNamedTSB<Field<"_0", Inner>, Field<"_1", Int>>>();
    }
    SUBCASE("a list of tuples with a list") {
        merges_as_in_order<Growing<hgraph::UnNamedTSB<Field<"_0", Rows>, Field<"_1", Int>>>>();
    }
}

} // TEST_SUITE
