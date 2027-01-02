// The provider of module examples.native_symbols for hgraph. hgl prepare wrote this file once and
// does not change it. Define here each function native_symbols.hpp declares.
#include "native_symbols.hpp"

#include <algorithm>
#include <cctype>
#include <functional>
#include <memory>
#include <string>

namespace hgl_native::examples_hgl::native_symbols_hgl::n_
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

struct Symbol_hgl::data
{
    ::hgraph::Str name;
    /// No part of what makes two symbols equal.
    ::hgraph::Str written;
};

bool Symbol_hgl::same(const data& lhs, const data& rhs) { return lhs.name == rhs.name; }
::std::size_t Symbol_hgl::hash(const data& value) { return ::std::hash<::hgraph::Str>{}(value.name); }
::hgraph::Str Symbol_hgl::text(const data& value) { return value.name; }
::hgraph::Str Symbol_hgl::name_hgl(const data& value) { return value.name; }
::hgraph::Str Symbol_hgl::written_hgl(const data& value) { return value.written; }

Symbol_hgl symbol_of_hgl(const ::hgraph::Str& text_hgl)
{
    return {::std::make_shared<const Symbol_hgl::data>(desk_symbol_hgl(text_hgl).value_or(""), text_hgl)};
}

::hgraph::Str heading_hgl(const ::hglrt::description& R_hgl)
{
    ::std::string names;
    for (const auto& field : R_hgl.fields)
    {
        if (!names.empty())
        {
            names += ",";
        }
        names += field.name;
        if (field.has_default)
        {
            names += "?";
        }
    }
    return ::hgraph::Str{names};
}
}
