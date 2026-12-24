// What crosses in entries: a dictionary within a tuple (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("the entries of a dictionary within a tuple cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Tuple<TS<i64>, Book<Count>>>();
    check<Tuple<TS<i64>, Book<TS<i64>>>>();
    check<Tuple<TS<i64>, Book<Set>>>();
}
