// What crosses in entries: a dictionary of tuples (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a dictionary's entries that are tuples cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<Tuple<TS<i64>, Count>>>();
    check<Book<Tuple<Duration, Duration>>>();
    check<Book<Tuple<TS<i64>, Set>>>();
}
