// A call of a channel as the compiler writes it (the language's SVC-12 to
// SVC-17, SVC-25, SVC-40, SVC-47), over the instances and nodes of channels.h
// and, where an adaptor of HGL serves the channel, of service_channels.h.
//
// An adaptor's graph is written once and may be bound at several paths, to
// providers of several types. So it knows a channel instance by its name and
// by the forms of what is sent and received, `End<R, S>`, and not by what
// serves it:
//
//     ::hglrt::channels::Adaptors adaptors_;             // before the run
//     // in the run's entry, within its `services::Composing`
//     const auto wire_ = ::hglrt::channels::serve<wire_hgl, R, S>(wiring_, adaptors_, "m::wire", ...);
//     w_::listener(wiring_, "m::wire", wire_.wake, wire_.status);
//     // in the adaptor's graph
//     ::hglrt::channels::receives(wire_called, ::hglrt::channels::Form::burst, 500);
//     auto heard = ::hglrt::channels::Call<Form::burst, R, S, true, false>{}(wiring_, sent, wire_called, wire_wake);
//
// R and S are the forms of the channel's result and of its parameter, each
// void where it has none.
#pragma once

#include <hglrt/channels.h>
#include <hglrt/collections.h>
#include <hglrt/control.h>
#include <hglrt/service_channels.h>
#include <hglrt/services.h>

#include <array>
#include <cstddef>
#include <expected>
#include <functional>
#include <initializer_list>
#include <memory>
#include <optional>
#include <source_location>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <typeindex>
#include <utility>
#include <vector>

namespace hglrt::channels {

/// What stands for the value of a form that a channel does not have.
struct Absent {};

/// What the enum To has for `value`, a member of From: a provider's header
/// declares each enum again, and `members` pairs the two (SVC-30, NATIVE-7).
/// An enum with no members (TYPE-7) has an empty mapping.
template <class From, class To>
[[nodiscard]] To member(From value, std::initializer_list<std::pair<From, To>> members) {
    for (const auto& [from, to] : members) {
        if (from == value) {
            return to;
        }
    }
    fail_uncoded("a provider's value has an enum value that is none of its members");
}

/// `value` with `convert` applied to what it holds, where it holds any.
template <class V, class F>
[[nodiscard]] auto within(const std::optional<V>& value, F convert)
    -> std::optional<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>> {
    if (!value.has_value()) {
        return std::nullopt;
    }
    return convert(*value);
}
template <class V, class F>
[[nodiscard]] auto within(const result<V>& value, F convert)
    -> result<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>> {
    if (!value.has_value()) {
        return std::unexpected(value.error());
    }
    return convert(*value);
}
template <class V, class F>
[[nodiscard]] auto within(const list<V>& value, F convert)
    -> list<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>> {
    list<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>> all;
    all.reserve(value.size());
    for (const auto& element : value) {
        all.push_back(convert(element));
    }
    return all;
}
template <class V, std::size_t N, class F>
[[nodiscard]] auto within(const std::array<V, N>& value, F convert)
    -> std::array<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>, N> {
    // Made in place, as an element need have no default.
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return std::array<std::remove_cvref_t<std::invoke_result_t<F&, const V&>>, N>{convert(value[I])...};
    }(std::make_index_sequence<N>{});
}
template <class K, class F>
[[nodiscard]] auto within(const set<K>& value, F convert)
    -> set<std::remove_cvref_t<std::invoke_result_t<F&, const K&>>> {
    set<std::remove_cvref_t<std::invoke_result_t<F&, const K&>>> all;
    all.reserve(value.size());
    for (const K& member : value) {
        all.insert(convert(member));
    }
    return all;
}
/// A dictionary's: `convert_key` for its keys, `convert` for its values.
template <class K, class V, class G, class F>
[[nodiscard]] auto within(const dict<K, V>& value, G convert_key, F convert)
    -> dict<std::remove_cvref_t<std::invoke_result_t<G&, const K&>>,
            std::remove_cvref_t<std::invoke_result_t<F&, const V&>>> {
    dict<std::remove_cvref_t<std::invoke_result_t<G&, const K&>>, std::remove_cvref_t<std::invoke_result_t<F&, const V&>>>
        all;
    all.reserve(value.size());
    for (const auto& [key, held] : value) {
        all.emplace(convert_key(key), convert(held));
    }
    return all;
}

/// The delta To, of the program's own types, of what a provider offers of its
/// header's (TYPE-16): `convert` makes the delta of each member, and
/// `convert_key` each key.
template <class To, class K, class G>
[[nodiscard]] To change(const set_delta<K>& offered, G convert_key) {
    return To{.added = within(offered.added, convert_key), .removed = within(offered.removed, convert_key)};
}
template <class To, class K, class V, class D, class G, class F>
[[nodiscard]] To change(const dict_delta<K, V, D>& offered, G convert_key, F convert) {
    return To{.updated = within(offered.updated, convert_key, convert),
              .removed = within(offered.removed, convert_key)};
}
template <class To, class L, class D, class F>
[[nodiscard]] To change(const list_delta<L, D>& offered, F convert) {
    To made{.removed = offered.removed, .size_modified = offered.size_modified};
    for (const auto& [position, delta] : offered.updated) {
        made.updated.emplace_hint(made.updated.end(), position, convert(delta));
    }
    return made;
}
/// A tuple's: `convert` makes the `updated` of the offered one's (TYPE-16c).
template <class To, class T, class... D, class F>
[[nodiscard]] To change(const tuple_delta<T, D...>& offered, F convert) {
    return To{convert(offered.updated), offered.removed};
}
template <class To, class T, class D, class F>
[[nodiscard]] To change(const nullable_delta<T, D>& offered, F convert) {
    return offered.value.has_value() ? To(convert(*offered.value)) : To(std::nullopt);
}

/// The fields that an offer of the struct whose delta `D` is says lost their
/// value (TYPE-16i). A name that is no field fails here, before the offer joins
/// another that is pending.
template <struct_change D>
[[nodiscard]] set<str> lost_fields(set<str> removed) {
    D offered{};
    offered.removed_ = std::move(removed);
    hglrt::detail::check_removed(offered, std::source_location::current());
    return std::move(offered.removed_);
}

namespace detail {
template <class Schema>
struct carried {
    using type = schema_value_t<Schema>;
    using delta = typename endpoint_read<Schema>::delta_type;
};
template <>
struct carried<void> {
    using type = Absent;
    using delta = Absent;
};
} // namespace detail

/// A channel instance as its call has it, whatever serves it. The nodes of
/// channels.h take it as they do a `Channel`.
template <class R, class S>
class End {
  public:
    /// `delta<R>`.
    using result_delta = typename detail::carried<R>::delta;
    using parameter = typename detail::carried<S>::type;

    explicit End(Instance& instance) : instance_(instance) {}
    End(const End&) = delete;
    End& operator=(const End&) = delete;
    virtual ~End() = default;

    [[nodiscard]] Instance& instance() const noexcept { return instance_; }
    [[nodiscard]] std::source_location bind_site() const { return instance_.bind_site(); }
    void live(bool is_live, datetime now) { instance_.live(is_live, now); }
    void sends_beside(services::detail::Wake node) { instance_.sends_beside(node); }
    [[nodiscard]] bool sends(bool ticked, datetime now) { return instance_.sends(ticked, now); }

    /// As `Receiving` has them.
    [[nodiscard]] virtual std::optional<result_delta> take() = 0;
    [[nodiscard]] virtual std::vector<result_delta> take_merged() = 0;
    [[nodiscard]] virtual list<result_delta> take_burst() = 0;

    /// As `Channel` has it.
    template <class Schema>
    void give(const parameter& value, datetime now) {
        static_assert(std::is_same_v<Schema, S>, "hglrt: a call sends the channel's parameter");
        send(value, now);
    }

  private:
    virtual void send(const parameter& value, datetime now) = 0;

    Instance& instance_;
};

namespace detail {

/// The end of a channel that the provider P serves. `Received` makes the
/// result's delta of what P offers, as it offers it, and `Sent` what P is given
/// of a value sent: a provider's header declares structs and enums of its own.
template <class P, class R, class S, class Received, class Sent>
class Served final : public End<R, S> {
    using Base = End<R, S>;

  public:
    /// The form of the result type where its delta is a type of its own.
    using Result = std::conditional_t<delta_is_value<R>, void, R>;
    using Serving = Channel<P, std::conditional_t<std::is_void_v<S>, void, typename Base::parameter>, Result,
                            std::conditional_t<std::is_void_v<R>, void, typename Base::result_delta>, Received>;

    Served(Serving& channel, Sent sent) : Base(channel), channel_(channel), sent_(std::move(sent)) {}

    [[nodiscard]] std::optional<typename Base::result_delta> take() override {
        if constexpr (std::is_void_v<R>) {
            return std::nullopt;
        } else {
            return channel_.take();
        }
    }
    [[nodiscard]] std::vector<typename Base::result_delta> take_merged() override {
        if constexpr (std::is_void_v<R>) {
            return {};
        } else {
            return channel_.take_merged();
        }
    }
    [[nodiscard]] list<typename Base::result_delta> take_burst() override {
        if constexpr (std::is_void_v<R>) {
            return {};
        } else {
            return channel_.take_burst();
        }
    }

  private:
    void send(const typename Base::parameter& value, datetime now) override {
        if constexpr (!std::is_void_v<S>) {
            channel_.template give<S>(value, now, sent_);
        }
    }

    Serving& channel_;
    Sent sent_;
};

/// Adds the channel instance `name` to the run being composed on this thread.
void opened(std::string_view name, std::type_index types, void* end, Instance& instance);
/// The instance `name`, which was opened as `types`.
services::detail::ChannelSite& found(std::string_view name, std::type_index types);
/// The same, whose one call is composed (SVC-13, item 2): a second call in one
/// graph fails its construction (RUN-4), and a child that starts again composes
/// the one call again (SVC-40, item 1).
/// `place` is that of the call among the sites of its channel, where the graph
/// has several.
services::detail::ChannelSite& composed(const hgraph::Wiring& wiring, std::string_view name,
                                        std::type_index types, std::size_t place);

template <class R, class S>
End<R, S>& end_of(const services::detail::ChannelSite& site) {
    return *static_cast<End<R, S>*>(site.end);
}

} // namespace detail

/// What the graph that calls a channel is given of its instance.
struct Opened {
    /// Ticks where the call may have something to take.
    hgraph::Port<hgraph::TS<i64>> wake;
    hgraph::Port<hgraph::TS<channel_status>> status;
    hgraph::Port<hgraph::TS<hglrt::error>> error;
};

/// Has the provider P serve the channel instance `name` of the run being
/// composed, on its root graph. The instances of `adaptors` start in the order
/// of these calls (CSVC-18).
template <class P, class R, class S, class Received = std::identity, class Sent = std::identity>
Opened serve(hgraph::Wiring& wiring, Adaptors& adaptors, std::string_view name, typename P::options options,
             Settings settings, Received received = {}, Sent sent = {}) {
    using End = channels::End<R, S>;
    using Served = detail::Served<P, R, S, Received, Sent>;
    using Serving = typename Served::Serving;
    settings.form = Form::uncalled;
    Serving& channel =
        adaptors.bind<P, typename Serving::parameter, typename Served::Result, typename Serving::result_delta>(
        std::move(options), std::move(settings), std::move(received));
    auto end = std::make_shared<Served>(channel, std::move(sent));
    detail::opened(name, typeid(End), static_cast<End*>(end.get()), channel);
    adaptors.keep(std::move(end));
    const auto wake = adaptors.wake(wiring, channel);
    const Opened opened{wake, status(wiring, wake, channel), status_error(wiring, wake, channel)};
    // The status has the run's first cycle run, read or not (CSVC-22).
    services::detail::add<services::detail::Kept<hgraph::TS<channel_status>>>(wiring, opened.status);
    return opened;
}

namespace detail {
/// Whether an adaptor of HGL serves the instance `name` of the run being
/// composed, and no native one (SVC-32).
[[nodiscard]] bool served_in_hgl(std::string_view name);
} // namespace detail

/// SVC-16: check a limit without registering a call. An empty name
/// means no instance is bound, so only positivity needs checking.
void check_burst(std::string_view name, i64 max_burst);

/// Says how the call of the channel `name` in the graph being composed
/// receives (SVC-16), whether or not that call is then composed: `max_burst`
/// is judged before the run wherever the call stands.
void receives(std::string_view name, Form form, std::optional<i64> max_burst = {});

/// How one of several sites receives, which the instance `name` is called at.
struct CallSite {
    std::string_view name;
    Form form;
    std::optional<i64> max_burst{};
    /// A skipped member slot occupies a position but never calls the instance.
    bool member_only = false;
};

namespace detail {
/// The member of the second of two sites where that is the call, and of the first
/// otherwise. Each tick of it is a tick (CSVC-13).
template <class T>
struct ChosenMember {
    static constexpr auto name = "hgl.channel.chosen_member";

    static void eval(hgraph::In<"first", hgraph::TS<T>, hgraph::InputValidity::Unchecked> first,
                     hgraph::In<"second", hgraph::TS<T>, hgraph::InputValidity::Unchecked> second,
                     hgraph::Scalar<"site", services::detail::Shared<services::detail::Chosen>> site,
                     hgraph::Out<hgraph::TS<T>> out) {
        const auto follow = [&](const auto& member) {
            if (member.modified()) {
                out.set(member.value());
            }
        };
        if (site.value().book->call) {
            follow(second);
        } else {
            follow(first);
        }
    }
};
} // namespace detail

/// The sites at which the graph being composed calls one channel, where it has
/// several: what `receives` is for one. An ordinary value chooses the site that is
/// composed (CTRL-15), and how the arrivals are received, their bound and the
/// members are that one's (SVC-13, item 2). Each `max_burst` is judged.
class CallSites {
  public:
    CallSites(std::initializer_list<CallSite> sites);

    /// Wire candidate ports before the body chooses a site. This alone
    /// does not compose a read, which may be inside an ordinary branch.
    template <class T>
    [[nodiscard]] hgraph::Port<hgraph::TS<T>>
    member(hgraph::Wiring& wiring, std::initializer_list<hgraph::Port<hgraph::TS<T>>> of) const {
        hgraph::Port<hgraph::TS<T>> chosen = *of.begin();
        if (of_one_instance()) {
            return chosen;
        }
        for (std::size_t place = 1; place < of.size(); ++place) {
            const services::detail::Shared<services::detail::Chosen> site{sites_->all.at(place).chosen};
            chosen = hgraph::wire<detail::ChosenMember<T>>(wiring, chosen, of.begin()[place], site);
        }
        return chosen;
    }

    /// SVC-40: a child graph composed a read of this member.
    void note_read() const { sites_->members = true; }

    /// SVC-13: record only reads reached while building this adaptor.
    template <class Port>
    [[nodiscard]] Port read(Port port) const {
        note_read();
        return port;
    }

    /// SVC-40: even a call in a temporal child counts at construction.
    void check_members() const;

  private:
    [[nodiscard]] bool of_one_instance() const;

    std::shared_ptr<services::detail::CallSites> sites_;
};

/// A channel call, as what the compiler calls a graph with. It is given what it
/// sends, where `Sends`, its `reset`, where `Resets`, and then the name of the
/// instance and its wake. `site` is its place in the graph's `CallSites`, where
/// it has them.
template <Form F, class R, class S, bool Sends, bool Resets>
struct Call {
    std::size_t site = 0;

    template <class... Inputs>
    auto operator()(hgraph::Wiring& wiring, const Inputs&... inputs) const {
        static_assert(sizeof...(Inputs) == 2 + Sends + Resets);
        const auto given = std::tie(inputs...);
        const std::string_view name = std::get<sizeof...(Inputs) - 2>(given);
        const hgraph::Port<hgraph::TS<i64>>& wake = std::get<sizeof...(Inputs) - 1>(given);
        if (detail::served_in_hgl(name)) {
            // SVC-47 item 2, FN-3 item 4: reset starts nothing again,
            // but the graph that produces it still runs.
            if constexpr (Resets) {
                hglrt::keep(wiring, std::get<Sends>(given));
            }
            const auto& instances = services::detail::composing()->instances;
            const services::detail::CallSite* chosen = services::detail::site_of(name, site);
            const services::Channel<F, S, R, Sends> call{
                name, chosen != nullptr ? chosen->max_burst : instances.find(name)->second.max_burst, site};
            if constexpr (Sends) {
                return call(wiring, std::get<0>(given));
            } else {
                return call(wiring);
            }
        }
        return native(wiring, given, name, wake, site);
    }

  private:
    /// The call where a native adaptor serves the instance.
    static auto native(hgraph::Wiring& wiring, const auto& given, std::string_view name,
                       const hgraph::Port<hgraph::TS<i64>>& wake, std::size_t site) {
        using End = channels::End<R, S>;
        End& end = detail::end_of<R, S>(detail::composed(wiring, name, typeid(End), site));
        const Handle<End> handle{&end};
        if constexpr (Resets) {
            reset(wiring, std::get<Sends>(given), end.instance());
        }
        if constexpr (Sends) {
            const hgraph::Port<S>& value = std::get<0>(given);
            hgraph::wire<Give<S, End>>(wiring, value, handle);
        }
        if constexpr (std::is_void_v<R>) {
            hgraph::wire<Live<End>>(wiring, handle);
        } else {
            return detail::taken<F, R>(wiring, wake, handle);
        }
    }
};

/// What a channel call in a child sends, where it is made outside that child
/// (SVC-25): composed before the child, which `services::holding` then names. One
/// of several sites sends where it is the call.
template <class R, class S>
struct Beside {
    std::size_t site = 0;

    void operator()(hgraph::Wiring& wiring, const hgraph::Port<S>& value, std::string_view name) const {
        if (detail::served_in_hgl(name)) {
            services::send_beside<S, R>(wiring, name, value, site);
            return;
        }
        services::detail::ChannelSite& channel = detail::found(name, typeid(End<R, S>));
        channel.beside.push_back(give_beside(wiring, value, detail::end_of<R, S>(channel),
                                             services::detail::chosen_at(name, site)));
        services::detail::note_beside(name, site, channel.beside.back());
    }
};

} // namespace hglrt::channels
