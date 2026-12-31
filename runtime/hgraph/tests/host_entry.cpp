// TST-15: register a test as a generated entry unit does, with only host.h.
#include <hglrt/host.h>

namespace {

void passes() {}

const hglrt::testing::Registration registered{"host.entry::passes", &passes};

} // namespace
