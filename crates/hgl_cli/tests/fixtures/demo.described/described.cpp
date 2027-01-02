#include "described.hpp"

#include <algorithm>
#include <cstddef>
#include <string>
#include <vector>

namespace hgl_native::demo_hgl::described_hgl::n_
{
namespace
{
using open_structs = ::std::vector<const ::hglrt::description*>;

/// All of `type`, which is inside each struct of `open`.
::std::string written(const ::hglrt::description& type, open_structs& open)
{
    ::std::string out{type.text};
    const auto joined = [&](const auto& parts, const auto& write) {
        for (::std::size_t i = 0; i < parts.size(); ++i)
        {
            if (i != 0) out += ", ";
            write(parts[i]);
        }
    };
    switch (type.kind)
    {
    case ::hglrt::kind::i64:
    case ::hglrt::kind::f64:
    case ::hglrt::kind::boolean:
    case ::hglrt::kind::str:
    case ::hglrt::kind::bytes:
    case ::hglrt::kind::date:
    case ::hglrt::kind::time:
    case ::hglrt::kind::datetime:
    case ::hglrt::kind::duration:
        return out;
    case ::hglrt::kind::enumeration:
        out += "(";
        joined(type.members, [&](const ::hglrt::description::member& each) {
            out += ::std::string{each.name} + " " + ::std::to_string(each.number);
        });
        return out + ")";
    case ::hglrt::kind::structure:
        // A description has one address, so a struct that holds itself is found again.
        if (::std::ranges::find(open, &type) != open.end()) return out;
        open.push_back(&type);
        out += "{";
        joined(type.fields, [&](const ::hglrt::description::field& each) {
            out += ::std::string{each.name} + ": " + written(each.type, open) + (each.has_default ? " =" : "");
        });
        open.pop_back();
        return out + "}";
    case ::hglrt::kind::list:
    case ::hglrt::kind::nullable:
        return out + "[" + written(*type.inner, open) + "]";
    case ::hglrt::kind::fixed_list:
        return out + "[" + ::std::to_string(type.size) + " of " + written(*type.inner, open) + "]";
    case ::hglrt::kind::dictionary:
        return out + "[" + written(*type.key, open) + ": " + written(*type.inner, open) + "]";
    case ::hglrt::kind::tuple:
        out += "[";
        joined(type.parts, [&](const ::hglrt::description* each) { out += written(*each, open); });
        return out + "]";
    }
    return out + " of a kind not known here";
}

::std::string written(const ::hglrt::description& type)
{
    open_structs open;
    return written(type, open);
}
}

::hgraph::Str outline_hgl(const ::hglrt::description& type) { return ::hgraph::Str{written(type)}; }

::hgraph::Str both_hgl(const ::hglrt::description& first, const ::hglrt::description& second,
                       const ::hgraph::Str& left, const ::hgraph::Str& right)
{
    return ::hgraph::Str{left + written(second) + ", " + written(first) + right};
}
}
