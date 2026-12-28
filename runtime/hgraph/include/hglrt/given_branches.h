// The branches of an `if` or a `switch` over a connection, where one takes or
// gives a connection with a plain abstract struct in it (TIME-9a.1): "One
// selected while the program runs ... The one that all it is selected from
// have, where they have one, and else its declared type."
//
// hgraph compiles a branch from the declared types of its boundary
// (`compile_subgraph`), and closes it as it composes it. Here a branch is given
// each connection as the graph around has it, a source of the wiring around
// that it captures, and all are composed before one is closed: what they give
// says then which struct the selection has.
#pragma once

#include <hglrt/boundary.h>
#include <hglrt/control.h>
#include <hglrt/given.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// The branches of one selection whose result is a connection of `S`, or that
/// has none, `void`.
template <class S>
class GivenBranches {
  public:
    /// `inputs` are the connections every branch takes.
    template <class... P>
    explicit GivenBranches(hgraph::Wiring& wiring, const P&... inputs)
        : wiring_(wiring), inputs_{inputs.erased()...}, given_{own_source(inputs)...} {}

    /// The branch `G` that `key` selects, with its configurations.
    template <class G, class... A>
    void add(hgraph::Value key, const A&... scalars) {
        open_.push_back(compose<G>(false, scalars...));
        open_.back().key = std::move(key);
    }

    /// The branch `G` that a key no other has selects. It `takes_key` where it
    /// fails for it (CTRL-6).
    template <class G, class... A>
    void otherwise(bool takes_key, const A&... scalars) {
        fallback_.emplace(compose<G>(takes_key, scalars...));
    }

    /// CTRL-2, CTRL-13: `if_` over these branches, with the sample of the one
    /// selected. `keeps` where a branch holds a sink (FN-3).
    auto if_(const hgraph::Port<hgraph::TS<hgraph::Bool>>& condition, bool keeps) {
        settle();
        auto branches = closed();
        auto key = detail::if_key(wiring_, condition.erased(), branches);
        return wired(condition, std::move(key), std::move(branches), absent(), keeps);
    }

    /// CTRL-2, CTRL-6: `switch_` over these branches.
    template <class K>
    auto switch_(const hgraph::Port<hgraph::TS<K>>& selector, bool keeps) {
        settle();
        using Key = keyed_form<hgraph::TS<hgraph::Optional<K>>>;
        auto branches = closed();
        for (auto& branch : branches) {
            branch.key = Key::whole(branch.key.view().template checked_as<K>());
        }
        auto lost = absent();
        lost.key = Key::whole(std::nullopt);
        branches.push_back(std::move(lost));
        auto key = hgraph::wire<detail::SwitchKey<K>>(wiring_, selector).erased();
        std::optional<hgraph::SwitchBranchGraph> fallback;
        if (fallback_) {
            fallback = close(*fallback_);
        }
        return wired(selector, std::move(key), std::move(branches), std::move(fallback), keeps);
    }

  private:
    static constexpr bool sink = std::is_void_v<S>;
    using Result = std::conditional_t<sink, std::monostate, hgraph::Port<std::conditional_t<sink, hgraph::SIGNAL, S>>>;

    /// A branch composed and not closed. Its ports name the wiring, which so
    /// stays where it is.
    struct Open {
        std::unique_ptr<hgraph::Wiring> child;
        std::vector<const detail::SchemaMeta*> schemas;
        Result result;
        hgraph::Value key;
        bool takes_key;
        std::string label;
    };

    template <class G, class... A>
    Open compose(bool takes_key, const A&... scalars) {
        using parameters = typename hgraph::StaticGraphSignature<G>::param_types;
        Open made{std::make_unique<hgraph::Wiring>(wiring_.child_wiring()), {}, {}, {}, takes_key,
                  std::string{hgraph::static_node_detail::diagnostic_name<G>()}};
        const auto values = std::forward_as_tuple(scalars...);
        const auto parameter = [&]<std::size_t I>() {
            using P = std::remove_cvref_t<std::tuple_element_t<I, parameters>>;
            if constexpr (detail::is_port<P>) {
                constexpr std::size_t at = hgraph::subgraph_wiring_detail::ports_before<parameters, I>();
                const auto* schema = hgraph::schema_descriptor<typename P::schema>::ts_meta();
                auto boundary = hgraph::WiringPortRef::boundary_source(at, {}, schema);
                if constexpr (detail::holds_abstract<typename P::schema>) {
                    boundary = detail::within_child(*made.child, given_.at(at - (takes_key ? 1 : 0)), boundary, schema);
                }
                return P{*made.child, std::move(boundary)};
            } else {
                return hgraph::graph_wiring_detail::make_scalar_param<P>(
                    std::get<hgraph::subgraph_wiring_detail::scalars_before<parameters, I>()>(values));
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            const auto schema = [&]<class P>(std::type_identity<P>) {
                if constexpr (detail::is_port<P>) {
                    made.schemas.push_back(hgraph::schema_descriptor<typename P::schema>::ts_meta());
                }
            };
            (schema(std::type_identity<std::remove_cvref_t<std::tuple_element_t<I, parameters>>>{}), ...);
            const hgraph::WiringPathScope path{*made.child, made.label};
            if constexpr (sink) {
                G::compose(*made.child, parameter.template operator()<I>()...);
            } else {
                made.result = G::compose(*made.child, parameter.template operator()<I>()...);
            }
        }(std::make_index_sequence<std::tuple_size_v<parameters>>{});
        return made;
    }

    /// The struct that every connection a branch gives has, none where they
    /// have more than one or the declared one.
    void settle() {
        if constexpr (!sink) {
            if constexpr (detail::plain_abstract<S>) {
                const auto* declared = hgraph::schema_descriptor<S>::ts_meta();
                const detail::SchemaMeta* common = nullptr;
                const auto take = [&](const Open& branch) {
                    if (!branch.result.stands_for_none()) {
                        const auto* schema = branch.result.own().schema;
                        common = common == nullptr || common == schema ? schema : declared;
                    }
                };
                for (const auto& branch : open_) {
                    take(branch);
                }
                if (fallback_) {
                    take(*fallback_);
                }
                if (common != declared) {
                    joined_ = common;
                }
            }
        }
    }

    hgraph::SwitchBranchGraph close(Open& branch) {
        const hgraph::WiringPathScope path{*branch.child, branch.label};
        std::optional<hgraph::WiringPortRef> result;
        if constexpr (!sink) {
            result = branch.result.erased();
            if constexpr (detail::plain_abstract<S>) {
                if (joined_ != nullptr && branch.result.stands_for_none()) {
                    keep(*branch.child, branch.result);
                    result = detail::struct_wiring(joined_).never(*branch.child);
                } else if (joined_ != nullptr) {
                    result = detail::declared_view(branch.result.own(), joined_);
                }
            }
        }
        auto graph = std::move(*branch.child).finish_subgraph(std::move(result), std::move(branch.schemas));
        graph.graph_builder.label(branch.label);
        return {std::move(branch.key), std::move(graph), branch.takes_key};
    }

    std::vector<hgraph::SwitchBranchGraph> closed() {
        std::vector<hgraph::SwitchBranchGraph> branches;
        for (auto& branch : open_) {
            branches.push_back(close(branch));
        }
        return branches;
    }

    /// CTRL-2: the branch of a condition or a selector that has no value.
    hgraph::SwitchBranchGraph absent() {
        if (joined_ == nullptr) {
            return detail::absent_branch<S>(wiring_, inputs_);
        }
        auto child = wiring_.child_wiring();
        std::vector<const detail::SchemaMeta*> schemas;
        for (const auto& input : inputs_) {
            schemas.push_back(input.schema);
        }
        auto silent = detail::struct_wiring(joined_).never(child);
        return {{}, std::move(child).finish_subgraph(std::move(silent), std::move(schemas))};
    }

    template <class Key>
    auto wired(const hgraph::Port<Key>& selector, hgraph::WiringPortRef key,
               std::vector<hgraph::SwitchBranchGraph> branches, std::optional<hgraph::SwitchBranchGraph> fallback,
               bool keeps) {
        if constexpr (sink) {
            hgraph::compiled::switch_sink_(wiring_, std::move(key), inputs_, std::move(branches), std::move(fallback));
        } else {
            auto selected = hgraph::compiled::switch_(wiring_, std::move(key), inputs_, std::move(branches),
                                                      std::move(fallback));
            selected.schema = joined_ != nullptr ? joined_ : hgraph::schema_descriptor<S>::ts_meta();
            if (keeps) {
                keep(wiring_, hgraph::Port<S>{wiring_, selected});
            }
            return hgraph::Port<S>{wiring_,
                                   detail::selected_result(wiring_, selector.erased(), selected, selected, 0)};
        }
    }

    hgraph::Wiring& wiring_;
    std::vector<hgraph::WiringPortRef> inputs_;
    std::vector<hgraph::WiringPortRef> given_;
    std::vector<Open> open_;
    std::optional<Open> fallback_;
    const detail::SchemaMeta* joined_ = nullptr;
};

} // namespace hglrt
