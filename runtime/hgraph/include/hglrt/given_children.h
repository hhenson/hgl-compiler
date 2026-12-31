// What the child graph of a map has of a connection with a plain abstract
// struct in it (TIME-9a.1, CTRL-7): "One selected while the program runs: ...
// as what core's `map` gives a child graph ... The one that all it is selected
// from have, where they have one, and else its declared type."
//
// One child graph serves every key, and its boundary has the declared fields.
// The connection around the child is so given to it beside its input, as data of
// its wiring. A child reads its own entry of that connection as a graph reads
// one at a key that moves (made.h), and what it was given whole as a branch does
// (given_branches.h).
#pragma once

#include <hglrt/given.h>
#include <hglrt/made.h>

#include <hgraph/types/generated.h>

namespace hglrt {

/// A connection of the graph around a child, as the child's wiring is given it.
/// hgraph leaves a type of its own as the C++ value it is.
template <class S>
struct Around {
    hgraph::Port<S> port;
};
template <class S>
Around<S> around(const hgraph::Port<S>& port) {
    return {port};
}

/// `input`, what a map gives its child whole or what the callback captures,
/// with what the graph around knows of it.
template <class S>
hgraph::Port<S> given_whole(hgraph::Wiring& child, const hgraph::Port<S>& input, const Around<S>& around) {
    return detail::given_inside<S>(child, input.erased(), [port = around.port] { return port.own(); },
                                   around.port.facts());
}

/// `member`, the entry or the element at `key`, the child's own, of the split
/// connection `around`, with the struct that every part of it has.
template <class S, class Key>
hgraph::Port<detail::part_schema_t<S>> given_member(hgraph::Wiring& child,
                                                    const hgraph::Port<detail::part_schema_t<S>>& member,
                                                    const Around<S>& around, const hgraph::Port<Key>& key) {
    using V = detail::part_schema_t<S>;
    const auto select = [&] { return member; };
    const auto& whole = around.port;
    if (whole.parts() == nullptr) {
        return detail::selected_of<V>(whole, select);
    }
    if (whole.facts()->open_parts) {
        return member;
    }
    if constexpr (detail::plain_abstract<V>) {
        // The child takes no input of the parts where they share no struct.
        detail::SelectedStruct selected{hgraph::schema_descriptor<V>::ts_meta()};
        for (const auto& part : *whole.parts()) {
            selected.take(part.second);
        }
        if (selected.common() == nullptr) {
            auto made = member;
            made.set_facts({.none = selected.none()});
            return made;
        }
    }
    const detail::Reach reach = [&child](const hgraph::WiringPortRef& part) {
        return detail::captured_inside(child, part);
    };
    const hgraph::Port<S> inside{child, GivenSource{reach(whole.erased()), detail::reached(whole.facts(), reach)}};
    return detail::selected_from<V>(inside, key, select);
}

} // namespace hglrt
