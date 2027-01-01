// What `conflate` publishes of a set, a struct and a tuple (CSVC-11; arrivals_merging.h).
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

TEST_SUITE("arrivals") {

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order, of a set, a struct, a tuple") {
    SUBCASE("a set") { merges_as_in_order<TSS<i64>>(); }
    SUBCASE("a struct") { merges_as_in_order<PairTS>(); }
    SUBCASE("a nullable struct") { merges_as_in_order<hglrt::null_or<DeepTS>>(); }
    SUBCASE("a tuple") { merges_as_in_order<hgraph::UnNamedTSB<Field<"_0", TSD<i64, Int>>, Field<"_1", Rows>>>(); }
}

} // TEST_SUITE
