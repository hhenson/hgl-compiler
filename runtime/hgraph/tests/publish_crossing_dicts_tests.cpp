// What crosses in entries: a dictionary (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a dictionary's entries cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<TS<i64>>>();
    check<Book<Set>>();
    check<Book<Count>>();
    check<Book<Duration>>();
}
