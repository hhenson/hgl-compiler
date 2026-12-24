// What crosses in positions: a list that grows (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a growing list's positions cross apart, and so does its size (SVC-52, SVC-53, CSVC-46)") {
    check<Grown<TS<i64>>>();
    check<Grown<Count>>();
    check<Grown<Set>>();
}
