// What crosses in entries: a dictionary whose entries hold one (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("the entries of a dictionary within another's entry cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<Book<TS<i64>>>>();
    check<Book<Book<Count>>>();
    check<Book<Tuple<TS<i64>, Book<TS<i64>>>>>();
}
