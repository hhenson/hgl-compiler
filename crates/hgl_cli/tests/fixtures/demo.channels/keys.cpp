#include "keys.hpp"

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
        for (const Asked_hgl& one : asked | ::std::views::reverse)
        {
            const auto& [client, request] = one.key_hgl;
            if (!out.try_send({client, request, one.to_hgl * 10})) { throw ::std::logic_error("an offer was refused"); }
        }
    }
    connector& out;
};
}

::std::unique_ptr<answerer_hgl> answerer_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Answerer>(out);
}
}
