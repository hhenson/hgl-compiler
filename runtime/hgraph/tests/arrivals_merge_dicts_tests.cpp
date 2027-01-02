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

TEST_CASE("CSVC-11, TIME-7: a key set and then left with no field in one batch stays (#5955)") {
    using D = Change<Pairs>;
    const auto given = [](const PairD& pair) { return D{{{2, pair}}, {}}; };
    const D no_b = given({.removed_ = {str{"b"}}});
    const D others{{{0, PairD{.b = 51}}, {1, PairD{.a = 94}}}, {}};
    D all = others;
    all.updated.emplace(2, PairD{.a = 7, .b = 8});
    const D removal{{}, {2}};
    SUBCASE("removed first") {
        check_merged<Pairs>(all, {removal, given({.b = 42}), no_b}, "{0:(_ 51) 1:(94 _) 2:(_ _)}");
    }
    SUBCASE("absent") {
        check_merged<Pairs>(others, {given({.b = 42}), no_b}, "{0:(_ 51) 1:(94 _) 2:(_ _)}");
    }
    SUBCASE("held") {
        check_merged<Pairs>(all, {given({.b = 42}), no_b}, "{0:(_ 51) 1:(94 _) 2:(7 _)}");
    }
    SUBCASE("removed after") {
        check_merged<Pairs>(all, {given({.b = 42}), no_b, removal, no_b}, "{0:(_ 51) 1:(94 _)}");
    }
    SUBCASE("never set") {
        check_merged<Pairs>(others, {no_b, given({.removed_ = {str{"a"}}})}, "{0:(_ 51) 1:(94 _)}");
    }
}

} // TEST_SUITE
