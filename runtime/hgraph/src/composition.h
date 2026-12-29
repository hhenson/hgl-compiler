// What the composition of a run's services keeps of a graph that is dropped
// (services.cpp, continuation.cpp).
#pragma once

#include <hglrt/services.h>

#include <map>
#include <set>
#include <string>

namespace hglrt::services::detail {

/// While it lives, graphs are composed that are then dropped: puts back what the
/// composition of the run notes of their clients and calls, which are composed
/// again.
class DroppedComposition {
  public:
    DroppedComposition();
    ~DroppedComposition();
    DroppedComposition(const DroppedComposition&) = delete;
    DroppedComposition& operator=(const DroppedComposition&) = delete;

  private:
    std::shared_ptr<Set> set_;
    std::set<std::string, std::less<>> in_children_{};
    /// The channels whose call was composed before.
    std::set<std::string, std::less<>> called_{};
    Counts counts_{};
};

} // namespace hglrt::services::detail
