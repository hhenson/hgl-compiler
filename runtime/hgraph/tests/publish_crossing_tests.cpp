// What crosses whole: a value, a set and a window (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a value, a set and a window cross as they are (SVC-53, CSVC-46)") {
    check<TS<i64>>();
    check<Set>();
    check<Count>();
    check<Duration>();
}
