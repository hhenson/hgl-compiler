// What crosses in positions: a tuple (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a tuple's positions cross apart, and one that loses its value does (SVC-52, SVC-53, CSVC-46)") {
    check<Tuple<TS<i64>, TS<i64>>>();
    check<Tuple<TS<i64>, Count>>();
    check<Tuple<Duration, Set>>();
    check<Tuple<TS<i64>, Tuple<Count, TS<i64>>>>();
}
