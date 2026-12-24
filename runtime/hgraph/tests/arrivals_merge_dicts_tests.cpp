// What `conflate` publishes of a dictionary (CSVC-11; arrivals_merging.h).
#include "arrivals_merging.h"

using namespace hglrt_arrivals_test;

TEST_SUITE("arrivals") {

TEST_CASE("CSVC-11, END-5: what is published once is what the offers publish in order, of a dictionary") {
    SUBCASE("a dictionary") { merges_as_in_order<TSD<i64, Int>>(); }
    SUBCASE("a dictionary of structs") { merges_as_in_order<Pairs>(); }
    SUBCASE("a dictionary of sets") { merges_as_in_order<TSD<i64, TSS<i64>>>(); }
    SUBCASE("a dictionary of nullables") { merges_as_in_order<TSD<i64, TS<Optional<i64>>>>(); }
}

} // TEST_SUITE
