#include "keys.hpp"

#include <optional>
#include <ranges>
#include <stdexcept>

namespace hgl_native::demo_hgl::channels_hgl::keys_hgl::n_
{
namespace
{
/// Answers each request with ten times what it asks: those of one cycle, which
/// it is given together, one by one and the last first.
struct Answerer final : answerer_hgl
{
    explicit Answerer(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const ::hglrt::list<Asked_hgl>& asked) override
    {
        // CSVC-6, SVC-30: both initial requests arrive as one batch.
        if (first_batch && !asked.empty())
        {
            if (asked.size() != 2 || asked[0].key_hgl == asked[1].key_hgl)
            {
                throw ::std::logic_error("expected two distinct request keys in the first batch");
            }
            first_batch = false;
        }
        for (const Asked_hgl& one : asked | ::std::views::reverse)
        {
            const auto& [client, request] = one.key_hgl;
            // TYPE-9, TYPE-14: the last request has no retained ID.
            const bool retain = one.to_hgl != 10;
            const auto last = retain ? ::std::optional{request} : ::std::nullopt;
            const auto control = retain ? ::std::optional{one.to_hgl} : ::std::nullopt;
            if (!out.try_send({client, request, last, control, one.to_hgl * 10}))
            {
                throw ::std::logic_error("an offer was refused");
            }
        }
    }
    connector& out;
    bool first_batch = true;
};
}

::std::unique_ptr<answerer_hgl> answerer_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Answerer>(out);
}
}
