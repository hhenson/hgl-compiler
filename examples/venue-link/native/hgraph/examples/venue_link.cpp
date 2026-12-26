#include "venue_link.hpp"

#include <hglrt/failure.h>

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <format>
#include <memory>
#include <semaphore>
#include <thread>
#include <utility>
#include <vector>

namespace hgl_native::examples_hgl::venue_link_hgl::n_
{
namespace
{
/// The largest `max_ahead` the semaphore can hold with one slot kept for
/// `Venue::stop()`'s wake-up `release()` (C++20 [thread.sema.cnt]).
constexpr ::std::ptrdiff_t max_ahead_limit = ::std::counting_semaphore<>::max() - 1;
static_assert(max_ahead_limit >= 1);

/// A venue played by a thread, as a socket's reader would be one.
class Venue final : public simulated_venue_hgl
{
  public:
    Venue(const options& given, connector& out)
        : given_{given},
          out_{out},
          room_{::std::make_shared<::std::counting_semaphore<>>(static_cast<::std::ptrdiff_t>(given.max_ahead_hgl))}
    {
    }
    ~Venue() override
    {
        if (reader_.joinable()) { reader_.join(); }
    }

    void start() override
    {
        stopped_ = false;
        out_.set_status(::hglrt::channel_status::connecting);
        out_.set_status(::hglrt::channel_status::connected);
    }

    void stop() override
    {
        stopped_ = true;
        // The reader may be waiting for the program to be done with a quote.
        // Release at most once for this semaphore's lifetime so the count
        // stays within `counting_semaphore::max()`.
        if (!stop_released_.exchange(true)) { room_->release(); }
    }

    /// Asked for its symbols, once in a run: their quotes come from a thread,
    /// and not from here. The run waits for this call, and only the run makes
    /// room for a quote, so nothing here may wait for either.
    void on_input(const ::hglrt::set<::hgraph::Str>& asked) override
    {
        if (reader_.joinable()) { return; }
        // A set has no order: this venue quotes by name.
        ::std::vector<::hgraph::Str> symbols{asked.begin(), asked.end()};
        ::std::ranges::sort(symbols);
        reader_ = ::std::thread{[this, symbols = ::std::move(symbols)] {
            for (::hgraph::Int quote = 0; quote < given_.quotes_hgl && !stopped_; ++quote)
            {
                const double middle = given_.first_hgl + 0.5 * static_cast<double>(quote);
                for (const ::hgraph::Str& symbol : symbols)
                {
                    room_->acquire();
                    if (stopped_) { return; }
                    // Its end makes room for another quote: when the cycle that
                    // took this one has ended. It owns the count, as it may go
                    // after this venue has.
                    ::hglrt::token done{room_.get(), [room = room_](void*) { room->release(); }};
                    // Waits while `max_pending` quotes are pending, and
                    // returns at once when the run stops. The token is moved: a
                    // copy kept here would put off its end.
                    out_.send_blocking({symbol, middle - 0.25, middle + 0.25}, ::std::move(done));
                }
            }
        }};
    }

  private:
    const options given_;
    connector& out_;
    ::std::atomic<bool> stopped_{false};
    ::std::atomic<bool> stop_released_{false};
    /// Room for the quotes that the program may have and not be done with:
    /// `max_ahead` of them. The reader of a socket would read no more while it
    /// has as many.
    ::std::shared_ptr<::std::counting_semaphore<>> room_;
    ::std::thread reader_;
};
}

::std::unique_ptr<simulated_venue_hgl> simulated_venue_hgl::make(const options& given, connector& out)
{
    // The options hold for the whole run, so a wrong one is told here, before
    // the run starts. With no room the venue would never send a quote, and one
    // slot is kept below `counting_semaphore::max()` for `stop()`'s wake-up.
    if (given.max_ahead_hgl <= 0 || ::std::cmp_greater(given.max_ahead_hgl, max_ahead_limit))
    {
        ::hglrt::fail(::hglrt::codes::out_of_range,
                      ::std::format("`max_ahead` must be between 1 and {}, got {}", max_ahead_limit,
                                    given.max_ahead_hgl));
    }
    return ::std::make_unique<Venue>(given, out);
}
}
