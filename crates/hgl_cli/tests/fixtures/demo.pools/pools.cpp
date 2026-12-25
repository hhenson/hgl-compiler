#include "pools.hpp"

#include <algorithm>
#include <cstring>
#include <utility>
#include <vector>

#include <hglrt/testing.h>

namespace hgl_native::demo_hgl::pools_hgl::n_
{
namespace
{
/// Each pool an adaptor was given, once. One outlives its run here.
::std::vector<::hglrt::BufferPool>& given_pools()
{
    static ::std::vector<::hglrt::BufferPool> pools;
    return pools;
}

/// Fills one buffer of `pool`, and offers it with no copy.
template <typename Adaptor>
struct Link final : Adaptor
{
    Link(const typename Adaptor::options& given, typename Adaptor::connector& out) : pool{given.pool_hgl}, out{out}
    {
        auto& pools = given_pools();
        if (::std::ranges::none_of(pools, [&](const auto& other) { return other.same(pool); })) { pools.push_back(pool); }
    }
    void start() override
    {
        ::hglrt::open_buffer open = pool.take();
        ::std::memset(open.data(), 'a', open.capacity());
        const auto filled = open.capacity();
        (void)out.try_send(::std::move(open).close(filled));
    }
    void stop() override {}
    ::hglrt::BufferPool pool;
    typename Adaptor::connector& out;
};

struct Rest final : rest_hgl
{
    void start() override {}
    void stop() override {}
    void on_input(const ::std::tuple<::hgraph::Int, ::hgraph::Int>&) override { ::hglrt::testing::stop_run(); }
};
}

::std::unique_ptr<link_hgl> link_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Link<link_hgl>>(given, out);
}
::std::unique_ptr<small_hgl> small_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Link<small_hgl>>(given, out);
}
::std::unique_ptr<rest_hgl> rest_hgl::make(const options&, connector&) { return ::std::make_unique<Rest>(); }

::hgraph::Bool forgotten_hgl()
{
    given_pools().clear();
    return true;
}
::hgraph::Int pools_given_hgl() { return static_cast<::hgraph::Int>(given_pools().size()); }
}
