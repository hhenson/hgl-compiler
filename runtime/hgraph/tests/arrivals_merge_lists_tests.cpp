// What `conflate` publishes of a list (CSVC-11; arrivals_merging.h).
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

TEST_SUITE("arrivals") {

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order, of a list") {
    SUBCASE("a list") { merges_as_in_order<Rows>(); }
    SUBCASE("a list of structs") { merges_as_in_order<Growing<PairTS>>(); }
    SUBCASE("a list of nullable structs") { merges_as_in_order<Growing<MaybePairTS>>(); }
    SUBCASE("a list of lists") { merges_as_in_order<Growing<Rows>>(); }
    SUBCASE("a fixed list of dictionaries") { merges_as_in_order<TSL<TSD<i64, Int>, 3>>(); }
    SUBCASE("a nullable fixed list") { merges_as_in_order<hglrt::null_or<TSL<Int, 3>>>(); }
}

} // TEST_SUITE
