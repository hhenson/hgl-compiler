// Written by hgl prepare, format 7: the provider of module examples.native_symbols for hgraph. Do not edit.
#pragma once

#include <cstddef>
#include <hglrt/described.h>
#include <hgraph/types/primitive_types.h>
#include <memory>
#include <optional>

namespace hgl_native::examples_hgl::native_symbols_hgl::n_
{
struct Symbol_hgl
{
    /// What a value holds. The author defines it, and the functions below.
    struct data;

    static bool same(const data& lhs, const data& rhs);
    static ::std::size_t hash(const data& value);
    static ::hgraph::Str text(const data& value);
    static ::hgraph::Str name_hgl(const data& value);
    static ::hgraph::Str written_hgl(const data& value);

    ::std::shared_ptr<const data> held;

    friend bool operator==(const Symbol_hgl& lhs, const Symbol_hgl& rhs)
    {
        return lhs.held == rhs.held || (lhs.held && rhs.held && same(*lhs.held, *rhs.held));
    }
};

::std::optional<::hgraph::Str> desk_symbol_hgl(const ::hgraph::Str& text_hgl);
::hgl_native::examples_hgl::native_symbols_hgl::n_::Symbol_hgl symbol_of_hgl(const ::hgraph::Str& text_hgl);
::hgraph::Str heading_hgl(const ::hglrt::description& R_hgl);
}
