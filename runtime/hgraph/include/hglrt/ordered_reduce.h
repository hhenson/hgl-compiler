// Core's RED-5 ordered reduction of a growing list.
#pragma once

#include <hglrt/calls.h>

#include <hglrt/endpoints.h>

#include <hgraph/types/generated.h>

#include <array>
#include <tuple>
#include <utility>
#include <vector>

namespace hglrt {

/// The connections and values an ordered fold's callback captures (FN-14),
/// handed to each step as one wiring-time `hgraph::Scalar<"captures", ...>`.
/// It is a `std::tuple` in all but name: hgraph maps a `std::tuple` to its
/// native tuple value (hgraph#2000), which a connection has none of, and
/// leaves a type of its own as the C++ value it is given.
template <class... T>
struct captures : std::tuple<T...> {
    using std::tuple<T...>::tuple;
};

namespace ordered_reduce_detail {

/// FN-14: a capture as the child graph of `wiring` reads it: a value is
/// itself, and a connection of the graph around it is an input of the child.
template <class T>
T entered(hgraph::Wiring&, const T& value) {
    return value;
}

/// hgraph finds the producer of a port of another graph by itself, but takes
/// a port that is itself an input of that graph for the child's own input of
/// the same index. The capture is registered here, as the port it is: a
/// `REF<S>` keeps its designation, beside a value port of the same source
/// (TIME-10, FN-16; core's END-10).
template <class S>
hgraph::Port<S> entered(hgraph::Wiring& wiring, const hgraph::Port<S>& port) {
    auto inner = wiring.capture_outer_source(port.erased());
    Calls::inherit(port.erased(), inner);
    return {wiring, std::move(inner)};
}

/// EXPR-9, EXPR-15: a fixed list or struct made of separate connections has
/// no output of its own for a `REF<S>` input to be bound to. It is registered
/// as the `S` it is, with a source for each part, and the graph that gives it
/// to a reference input makes the reference there, where its first designation
/// is published as the step starts.
template <class S>
hgraph::Port<hgraph::REF<S>> entered(hgraph::Wiring& wiring, const hgraph::Port<hgraph::REF<S>>& port) {
    auto source = port.erased();
    if (source.is_structural_source()) {
        source.schema = hgraph::schema_descriptor<S>::ts_meta();
    }
    auto inner = wiring.capture_outer_source(std::move(source));
    Calls::inherit(port.erased(), inner);
    return {wiring, std::move(inner)};
}

template <class... T>
captures<T...> entered(hgraph::Wiring& wiring, const captures<T...>& outer) {
    return std::apply(
        // Braces register the captures in their written order.
        [&](const auto&... capture) { return captures<T...>{entered(wiring, capture)...}; },
        static_cast<const std::tuple<T...>&>(outer)
    );
}

/// The callback as the graph of the present branch, with its captures as
/// inputs of that graph.
template <class Combiner, class Accumulator, class Member, class... Captures>
struct EnteredCombiner {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring& wiring, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member> member,
        hgraph::Scalar<"captures", Captures>... captures
    ) {
        return Combiner::compose(wiring, accumulator, member,
                                 hgraph::Scalar<"captures", Captures>{entered(wiring, captures.value())}...);
    }
};

template <class Accumulator, class Member>
struct MemberPresent {
    static void eval(
        hgraph::In<"accumulator", Accumulator, hgraph::InputValidity::Unchecked> accumulator,
        hgraph::In<"member", Member, hgraph::InputValidity::Unchecked> member,
        hgraph::Out<hgraph::TS<hgraph::Bool>> out
    ) {
        Calls step;
        const auto present = fn_valid(accumulator) && fn_valid(member);
        if (!out.valid() || present != out.value().checked_as<hgraph::Bool>()) {
            out.set(present);
        }
    }
};

template <class Accumulator, class Member>
struct PassAccumulator {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring&, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member>
    ) {
        return accumulator;
    }
};

template <class Combiner, class Accumulator, class Member, class... Captures>
struct GuardedCombiner {
    static hgraph::Port<Accumulator> compose(
        hgraph::Wiring& wiring, hgraph::Port<Accumulator> accumulator, hgraph::Port<Member> member,
        hgraph::Scalar<"captures", Captures>... captures
    ) {
        // RED-2, RED-5: either the accumulator or the active member can arrive
        // or be withdrawn. Select the combiner only while both satisfy HGL
        // `valid`; otherwise forward the accumulator (including its invalid
        // state) so the step stops and resets its state.
        Calls step;
        const auto present = hgraph::wire<MemberPresent<Accumulator, Member>>(wiring, accumulator, member);
        const std::array inputs{accumulator.erased(), member.erased()};
        // Reserve the two explicit slots before any additional captures.
        auto origins = Calls::inputs(inputs);
        std::vector<hgraph::SwitchBranchGraph> branches;
        // FN-14: the step registers any connections the callback captures,
        // and the present branch the step's. The switch carries them.
        using Present = EnteredCombiner<Combiner, Accumulator, Member, Captures...>;
        auto branch = compile_child<Present>(wiring, std::move(origins), entered(wiring, captures.value())...);
        branches.push_back({hgraph::Value{hgraph::Bool{true}}, std::move(branch)});
        hgraph::SwitchBranchGraph absent{
            {}, hgraph::compile_subgraph<PassAccumulator<Accumulator, Member>>(wiring)};
        return {wiring, hgraph::compiled::switch_(wiring, present.erased(), inputs, std::move(branches),
                                                 std::move(absent))};
    }
};

} // namespace ordered_reduce_detail

/// RED-5: fold the valid positions of a growing list from a live seed.
template <class Combiner, class Accumulator, class Member, class... Captures>
hgraph::Port<Accumulator> ordered_list_reduce(
    hgraph::Wiring& wiring, hgraph::Port<hgraph::TSL<Member>> items, hgraph::Port<Accumulator> zero,
    const Captures&... captures
) {
    using Step = ordered_reduce_detail::GuardedCombiner<Combiner, Accumulator, Member, Captures...>;
    auto result = hgraph::compiled::reduce_(
        wiring, items.erased(), hgraph::compile_subgraph<Step>(wiring, captures...),
        zero.erased(), hgraph::compiled::ReduceOrder::Ordered
    );
    return {wiring, std::move(result)};
}

} // namespace hglrt
