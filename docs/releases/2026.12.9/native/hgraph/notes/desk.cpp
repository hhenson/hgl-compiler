// The provider of module notes.desk for hgraph. hgl prepare wrote this file once and
// does not change it. Define here each function desk.hpp declares.
#include "desk.hpp"

#include <algorithm>
#include <cctype>

namespace hgl_native::notes_hgl::desk_hgl::n_
{
::std::optional<::hgraph::Str> desk_symbol_hgl(const ::hgraph::Str& text_hgl)
{
    const auto blank = [](unsigned char c) { return std::isspace(c) != 0; };
    const auto first = std::ranges::find_if_not(text_hgl, blank);
    const auto last = std::find_if_not(text_hgl.rbegin(), text_hgl.rend(), blank).base();
    if (first >= last)
    {
        return std::nullopt;
    }
    ::hgraph::Str symbol{first, last};
    for (char& c : symbol)
    {
        const auto letter = static_cast<unsigned char>(c);
        if (std::isalnum(letter) == 0 && c != '.' && c != '/')
        {
            return std::nullopt;
        }
        c = static_cast<char>(std::toupper(letter));
    }
    return symbol;
}
}
