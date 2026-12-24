// What crosses in entries: a dictionary within a list (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("the entries of a dictionary within a list cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Pair<Book<TS<i64>>>>();
    check<Grown<Book<TS<i64>>>>();
}
