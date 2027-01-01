#include "venue_requests.hpp"

#include <stdexcept>

namespace hgl_native::examples_hgl::venue_requests_hgl::n_
{
namespace
{
/// A venue that returns the ID of the preceding request with each receipt.
class Receipts final : public simulated_receipts_hgl
{
  public:
    explicit Receipts(connector& out) : out_{out} {}

    void start() override { last_.reset(); }
    void stop() override {}

    void on_input(const ::hglrt::list<Query_hgl>& pending) override
    {
        for (const Query_hgl& query : pending)
        {
            const auto& [client, request] = query.key_hgl;
            if (!out_.try_send({client, request, last_}))
            {
                throw ::std::runtime_error{"the receipt queue is full"};
            }
            last_ = request;
        }
    }

  private:
    connector& out_;
    ::std::optional<::hglrt::request_id> last_;
};
}

::std::unique_ptr<simulated_receipts_hgl> simulated_receipts_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Receipts>(out);
}
}
