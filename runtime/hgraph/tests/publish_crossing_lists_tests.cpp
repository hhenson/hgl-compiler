// What crosses in positions: a list of a fixed size (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a fixed list's positions cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Pair<TS<i64>>>();
    check<Pair<Duration>>();
    check<Tuple<Set, Pair<TS<i64>>>>();
}
