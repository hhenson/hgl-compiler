// What crosses in entries: dictionaries three and four deep (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("the entries of dictionaries three and four deep cross apart (SVC-52, SVC-53, CSVC-46)") {
    check<Book<Book<Book<TS<i64>>>>>();
    check<Book<Book<Book<Book<TS<i64>>>>>>();
    check<Book<Book<Book<Count>>>>();
}
