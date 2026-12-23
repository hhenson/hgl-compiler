// The provider of module notes.venue for hgraph. hgl prepare wrote this file once and
// does not change it. Define here each function venue.hpp declares.
#include "venue.hpp"

#include <atomic>
#include <thread>

namespace hgl_native::notes_hgl::venue_hgl::n_
{
namespace
{
/// A venue played by a thread, which stands for a socket's reader.
class Venue final : public simulated_hgl
{
  public:
    Venue(const options& given, connector& out) : first_{given.first_hgl}, out_{out} {}
    ~Venue() override
    {
        if (reader_.joinable()) { reader_.join(); }
    }

    void start() override { out_.set_status(::hglrt::channel_status::connected); }
    void stop() override { stopped_ = true; }

    /// Asked for a symbol: the thread sends its prices. The run waits for
    /// this call, so nothing here may wait for the run.
    void on_input(const ::hgraph::Str&) override
    {
        if (reader_.joinable()) { return; }
        reader_ = ::std::thread{[this] {
            for (int price = 0; price < 3 && !stopped_; ++price)
            {
                out_.send_blocking(first_ + 0.5 * price);
            }
        }};
    }

  private:
    const double first_;
    connector& out_;
    ::std::atomic<bool> stopped_{false};
    ::std::thread reader_;
};
}

::std::unique_ptr<simulated_hgl> simulated_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Venue>(given, out);
}
}
