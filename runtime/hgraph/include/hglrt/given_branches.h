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
#include <hglrt/continuation.h>
#include <hglrt/control.h>
#include <hglrt/given.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

/// The struct of one connection that is selected from several of a plain abstract
/// struct while the program runs (TIME-9a.1).
class JoinedStruct {
  public:
    explicit JoinedStruct(const SchemaMeta* declared) : selected_(declared) {}

    template <plain_abstract S>
    void take(const hgraph::Port<S>& port) {
        selected_.take(port.given_struct());
        // A live read that carries the concrete fields joins as a literal does.
        whole_ = whole_ && port.known() == nullptr;
    }

    /// The struct that all have, where each gives every field of it. Null otherwise.
    [[nodiscard]] const SchemaMeta* whole() const { return whole_ ? selected_.common() : nullptr; }

    /// What is known of the one selected.
    [[nodiscard]] GivenFacts facts() const {
        return {.known = whole() != nullptr ? nullptr : selected_.common(), .none = selected_.none()};
    }

    /// `port`, one of those taken, as each of them is given on.
    template <plain_abstract S>
    [[nodiscard]] hgraph::WiringPortRef source(hgraph::Wiring& wiring, const hgraph::Port<S>& port) const {
        const auto* struct_ = whole();
        if (struct_ == nullptr) {
            return port.erased();
        }
        if (!port.stands_for_none()) {
            return declared_view(port.own(), struct_);
        }
        keep(wiring, port);
        auto silent = struct_wiring(struct_).never(wiring);
        // A field written to one that stands for none still ticks.
        return stands_for_none(port.own()) ? silent : none_as(port.own(), silent);
    }

  private:
    SelectedStruct selected_;
    bool whole_ = true;
};

} // namespace detail

/// A copy of the tail of a returning selection, as [`Continuation`], and the
/// `bindings` of plain abstract structs that its branches give the tail. After the
/// selection each is one connection (CTRL-14), so every copy knows of it what the
/// others do.
template <class... S>
class SettledContinuation {
  public:
    SettledContinuation(std::size_t id, hgraph::Wiring& wiring, const hgraph::Port<S>&... bindings)
        : wiring_(wiring), joined_(taken(detail::joined_bindings(id), bindings...)), continuation_(id) {}

    /// `binding`, the one at `at` or a reference to it, as the tail has it.
    template <class T>
    [[nodiscard]] hgraph::Port<T> settled(std::size_t at, const hgraph::Port<T>& binding) const {
        const auto& joined = *joined_.at(at);
        hgraph::Port<T> made{wiring_, joined.source(wiring_, binding)};
        made.set_facts(joined.facts());
        return made;
    }

  private:
    using Joined = std::vector<std::shared_ptr<detail::JoinedStruct>>;

    /// Before the continuation, which leaves the branch in a rehearsal.
    static const Joined& taken(Joined& joined, const hgraph::Port<S>&... bindings) {
        if (joined.empty()) {
            (joined.push_back(std::make_shared<detail::JoinedStruct>(hgraph::schema_descriptor<S>::ts_meta())), ...);
        }
        std::size_t at = 0;
        (joined.at(at++)->take(bindings), ...);
        return joined;
    }

    hgraph::Wiring& wiring_;
    const Joined& joined_;
    Continuation continuation_;
};

/// The branches of one selection whose result is a connection of `S`, or that
/// has none, `void`. `S` holds `several` connections where the selection gives
/// more than one (CTRL-14).
template <class S, bool several = false>
class GivenBranches {
    struct Open;

  public:
    /// `inputs` are the connections every branch takes.
    template <class... P>
    explicit GivenBranches(hgraph::Wiring& wiring, const P&... inputs)
        : wiring_(wiring), shaped_(branch_inputs(std::vector<hgraph::WiringPortRef>{inputs.erased()...})),
          given_{given(inputs)...} {}

    /// SVC-13: name the switch before the individual samples hide its node.
    std::function<void(const hgraph::Port<std::conditional_t<std::is_void_v<S>, hgraph::SIGNAL, S>>&)> on_selection;

    /// The branch `G` that `key` selects, with its configurations.
    template <class G, class... A>
    void add(hgraph::Value key, const A&... scalars) {
        add(std::move(key), open<G>(scalars...));
    }

    /// The branch `G` that a key no other has selects. It `takes_key` where it
    /// fails for it (CTRL-6).
    template <class G, class... A>
    void otherwise(bool takes_key, const A&... scalars) {
        fallback_ = compose<G>(takes_key, scalars...);
    }

    /// A branch composed and not closed, which `SharedContinuation` can keep.
    template <class G, class... A>
    [[nodiscard]] auto open(const A&... scalars) {
        return compose<G>(false, scalars...);
    }
    /// The branch `made` that `key` selects.
    void add(hgraph::Value key, std::shared_ptr<Open> made) {
        made->key = std::move(key);
        open_.push_back(std::move(made));
    }
    /// The branch `made` that a key no other has selects.
    void otherwise(bool, std::shared_ptr<Open> made) { fallback_ = std::move(made); }

    /// SVC-39: after composition, disconnect an unused capture without
    /// changing the type facts or boundary shapes supplied to the branches.
    void replace_source(std::size_t index, hgraph::WiringPortRef source) {
        shaped_.sources.at(index) = std::move(source);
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
        auto branches = closed();
        auto key = detail::switch_key(wiring_, selector, branches, absent());
        std::optional<hgraph::SwitchBranchGraph> fallback;
        if (fallback_ != nullptr) {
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

    // SVC-23, SVC-39: forwarding an input into a nested selection
    // must not itself force the outer branch to capture it.
    struct Input {
        std::function<hgraph::WiringPortRef()> own;
        detail::GivenFactsRef facts;
    };

    template <class P>
    static Input given(const hgraph::Port<P>& input) {
        if constexpr (detail::holds_abstract<P>) {
            return {[input] { return input.own(); }, input.facts()};
        } else {
            return {};
        }
    }

    template <class G, class... A>
    std::shared_ptr<Open> compose(bool takes_key, const A&... scalars) {
        using parameters = typename hgraph::StaticGraphSignature<G>::param_types;
        Calls scope(Calls::inputs(shaped_.sources, takes_key));
        Open made{std::make_unique<hgraph::Wiring>(wiring_.child_wiring()), {}, {}, {}, takes_key,
                  std::string{hgraph::static_node_detail::diagnostic_name<G>()}};
        // No spare room: ASan reports it as overflow once hgraph, not instrumented, appends there.
        made.schemas.reserve(detail::ports_before<parameters, std::tuple_size_v<parameters>>());
        const auto values = std::forward_as_tuple(scalars...);
        const auto parameter = [&]<std::size_t I>() {
            using P = std::remove_cvref_t<std::tuple_element_t<I, parameters>>;
            if constexpr (detail::is_port<P>) {
                constexpr std::size_t at = hgraph::subgraph_wiring_detail::ports_before<parameters, I>();
                const auto* schema = hgraph::schema_descriptor<typename P::schema>::ts_meta();
                // EXPR-9, EXPR-15: one made of separate connections has an input
                // at each position. The branch that fails reads its key alone.
                auto boundary = takes_key || shaped_.shapes.empty()
                                    ? hgraph::WiringPortRef::boundary_source(at, {}, schema)
                                    : shaped_.shapes.at(at);
                if constexpr (detail::holds_abstract<typename P::schema>) {
                    const auto& input = given_.at(at - (takes_key ? 1 : 0));
                    return detail::given_inside<typename P::schema>(*made.child, boundary, input.own, input.facts);
                } else {
                    return P{*made.child, std::move(boundary)};
                }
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
                // A position with no source never ticks.
                if (made.result.erased().is_null_source()) {
                    made.result = never<S>(*made.child);
                }
            }
        }(std::make_index_sequence<std::tuple_size_v<parameters>>{});
        return std::make_shared<Open>(std::move(made));
    }

    /// The struct that every connection a branch gives has, none where they
    /// have more than one or the declared one.
    void settle() {
        if constexpr (detail::holds_abstract<S>) {
            std::vector<GivenSource> alternatives;
            for (const auto& branch : open_) {
                alternatives.push_back(branch->result.given());
            }
            if (fallback_) {
                alternatives.push_back(fallback_->result.given());
            }
            shape_ = detail::SelectionShape::join(declared(), alternatives);
        }
    }

    hgraph::SwitchBranchGraph close(Open& branch) {
        // TIME-9a.1, FN-3: packing wires nodes in the branch, after the calls of its
        // body have left theirs. They are no calls of the graph around: an equal
        // constant there would be a connection of another wiring.
        Calls scope(Calls::inputs(shaped_.sources, branch.takes_key));
        const hgraph::WiringPathScope path{*branch.child, branch.label};
        std::optional<hgraph::WiringPortRef> result;
        if constexpr (detail::holds_abstract<S>) {
            if (branch.result.stands_for_none()) {
                keep(*branch.child, branch.result);
            }
            result = shape_->pack(*branch.child, branch.result.given());
        } else if constexpr (!sink) {
            result = branch.result.erased();
        }
        auto graph = std::move(*branch.child).finish_subgraph(std::move(result), std::move(branch.schemas));
        graph.graph_builder.label(branch.label);
        return {std::move(branch.key), std::move(graph), branch.takes_key};
    }

    std::vector<hgraph::SwitchBranchGraph> closed() {
        std::vector<hgraph::SwitchBranchGraph> branches;
        for (auto& branch : open_) {
            branches.push_back(close(*branch));
        }
        return branches;
    }

    /// CTRL-2: the branch of a condition or a selector that has no value.
    hgraph::SwitchBranchGraph absent() {
        if constexpr (!detail::holds_abstract<S>) {
            return detail::absent_branch<S>(wiring_, shaped_.sources);
        } else {
            Calls scope(Calls::inputs(shaped_.sources));
            auto child = wiring_.child_wiring();
            std::vector<const detail::SchemaMeta*> schemas;
            // No spare room, as in `compose`: hgraph appends to it.
            schemas.reserve(shaped_.sources.size());
            for (const auto& input : shaped_.sources) {
                schemas.push_back(input.schema);
            }
            auto silent = shape_->pack(child, never<S>(child).given());
            return {{}, std::move(child).finish_subgraph(std::move(silent), std::move(schemas))};
        }
    }

    template <class Key>
    auto wired(const hgraph::Port<Key>& selector, hgraph::WiringPortRef key,
               std::vector<hgraph::SwitchBranchGraph> branches, std::optional<hgraph::SwitchBranchGraph> fallback,
               bool keeps) {
        if constexpr (sink) {
            hgraph::compiled::switch_sink_(wiring_, std::move(key), shaped_.sources, std::move(branches),
                                           std::move(fallback));
        } else {
            auto selected = hgraph::compiled::switch_(wiring_, std::move(key), shaped_.sources, std::move(branches),
                                                      std::move(fallback));
            selected.schema = shape_ ? shape_->transport : declared();
            if (on_selection) {
                // SVC-13: name the switch node before a projection of a
                // concrete struct turns the declared view into separate ports.
                auto host = selected;
                host.schema = declared();
                on_selection(hgraph::Port<S>{wiring_, std::move(host)});
            }
            if (keeps && !detail::holds_abstract<S>) {
                keep(wiring_, hgraph::Port<S>{wiring_, selected});
            }
            if constexpr (detail::holds_abstract<S>) {
                if constexpr (several) {
                    if (shape_->children.empty() && !shape_->facts) {
                        auto outputs = selected_results(wiring_, selector, hgraph::Port<S>{wiring_, selected});
                        return keeps ? keep(wiring_, outputs) : outputs;
                    }
                }
                const auto sample = [&](hgraph::WiringPortRef part, i64 index) {
                    if (!shape_->children.empty()) {
                        const auto* ref = hgraph::TypeRegistry::instance().ref(part.schema);
                        part = hgraph::graph_wiring_detail::adapt_source_for_input(wiring_, ref, part);
                    }
                    return detail::selected_result(wiring_, selector.erased(), selected, part, index);
                };
                hgraph::Port<S> result{wiring_, shape_->unpack(selected, sample, several)};
                return keeps ? keep(wiring_, result) : result;
            } else if constexpr (several) {
                return selected_results(wiring_, selector, hgraph::Port<S>{wiring_, selected});
            } else {
                hgraph::Port<S> result{wiring_,
                                       detail::selected_result(wiring_, selector.erased(), selected, selected, 0)};
                return result;
            }
        }
    }

    static const detail::SchemaMeta* declared() {
        if constexpr (sink) {
            return nullptr;
        } else {
            return hgraph::schema_descriptor<S>::ts_meta();
        }
    }

    hgraph::Wiring& wiring_;
    BranchInputs shaped_;
    std::vector<Input> given_;
    std::vector<std::shared_ptr<Open>> open_;
    std::shared_ptr<Open> fallback_;
    std::optional<detail::SelectionShape> shape_;
};

} // namespace hglrt
