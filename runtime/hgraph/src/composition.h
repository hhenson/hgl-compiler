// What the composition of a run's services notes of a graph that may be dropped
// (services.cpp, continuation.cpp).
#pragma once

#include <hglrt/services.h>

#include <map>
#include <set>
#include <string>

namespace hglrt::services::detail {

/// What the composition of the run has noted of clients and calls. The graphs composed
/// after it is made may be dropped, and are then composed again.
class NotedComposition {
  public:
    NotedComposition();
    /// Has the composition note no more than it had.
    void put_back();

  private:
    std::shared_ptr<Set> set_;
    std::set<std::string, std::less<>> in_children_{};
    /// The channels whose call was composed before.
    std::set<std::string, std::less<>> called_{};
    Counts counts_{};
};

} // namespace hglrt::services::detail
