#include "octets.hpp"

#include <string>
#include <string_view>

namespace hgl_native::demo_hgl::octets_hgl::n_
{
::hglrt::bytes cut_hgl(const ::hgraph::Str& text)
{
    ::hglrt::bytes joined;
    for (const char each : text) joined.append(::hglrt::bytes{::std::string(600, each)});
    return joined;
}

::hglrt::bytes whole_hgl(const ::hgraph::Str& text) { return ::hglrt::bytes{cut_hgl(text).text()}; }

::hgraph::Int blocks_hgl(const ::hglrt::bytes& data)
{
    ::hgraph::Int count = 0;
    data.each_block([&](::std::string_view) { ++count; });
    return count;
}

::hglrt::list<::hglrt::bytes> cuts_hgl(const ::hglrt::list<::hgraph::Str>& texts)
{
    ::hglrt::list<::hglrt::bytes> all;
    for (const ::hgraph::Str& text : texts) all.push_back(cut_hgl(text));
    return all;
}
}
