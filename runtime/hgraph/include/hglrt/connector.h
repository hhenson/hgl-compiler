// What a native adaptor's author calls (the language's SVC-30, SVC-31; core's
// CSVC-9): the connector, "the part of a native adaptor that the compiler
// supplies". The header of a provider's module includes this one, beside its
// native value functions (docs/hgraph-target.md, "Providers"), and nothing of
// the precompiled header.
//
// `link` is every channel's, and `connector<D>` that of a channel with a
// result type. Each is an interface: channels.h implements it.
//
// The connector outlives the provider's object, that of every channel of the
// run until the last of these objects has gone. Each call here is safe from
// any thread, but for `send_blocking`, which waits: no thread on which the run
// is calling `start`, `on_input` or `stop` may make it (CSVC-9, item 3). While
// the channel is closed, before a `start`, and from a `stop` or a terminal
// `failed`, each does nothing (CSVC-31).
#pragma once

#include <hglrt/buffer_pool.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <memory>

namespace hglrt {

/// Core's `channel_status` (CSVC-4), the state of a channel's link, its
/// members in core's order.
enum class channel_status { not_connected, connecting, connected, failed };

/// The names of core's `channel_status` (values.h, `EnumNames`).
constexpr EnumNames<channel_status, 4> hgl_enum(channel_status) noexcept {
    return {"core::channel_status",
            {{channel_status::not_connected, "not_connected"},
             {channel_status::connecting, "connecting"},
             {channel_status::connected, "connected"},
             {channel_status::failed, "failed"}}};
}

/// A channel's link, as the adaptor that serves it sets its status.
class link {
  public:
    link(const link&) = delete;
    link& operator=(const link&) = delete;

    /// Sets the status, delivered in a later cycle, in the order set and one
    /// in a cycle (CSVC-13). `failed` carries an error (CSVC-4), so it is
    /// `set_failed`'s: given here it throws `std::invalid_argument`. A setting
    /// that finds `max_status_pending` waiting ends the adaptor instead, with a
    /// terminal `failed` of the code `channel.flapping` (CSVC-34).
    virtual void set_status(channel_status status) = 0;

    /// Sets the status to `failed` with `failure`, a setting as any other: the
    /// link may go back to `connecting` (CSVC-4).
    virtual void set_failed(error failure) = 0;

    /// Ends the adaptor with a terminal `failed` and `failure` (CSVC-40). The
    /// settings that wait are discarded, the channel is closed from this call,
    /// `stop` is called once no other call of the adaptor is under way, and
    /// only a reset starts it again (CSVC-42).
    virtual void end_failed(error failure) = 0;

    /// The run's own buffer pool (CAP-9, item 3), for an adaptor that has no option of the type `BufferPool`. It is
    /// there on any thread, whether the channel is open or closed, and may be kept.
    [[nodiscard]] virtual BufferPool buffer_pool() const = 0;

  protected:
    link() = default;
    ~link() = default;
};

/// What may come with an offer (CSVC-9, item 9): an object of the provider's
/// that the connector lets go once, by which the provider learns that the
/// program has done with what it offered. It is let go
///
///   - when the cycle that took the arrival has ended;
///   - by the time the call returns, where the offer is refused, does nothing,
///     or is made to a channel that no call names;
///   - when the run ends, with an arrival that no cycle took.
///
/// Those that are let go together go one by one, in the order in which their
/// offers were accepted, whichever channels of the run took them.
///
/// An arrival that stands for several offers holds the token of each. Under
/// `conflate` it holds the last that was given, and lets the one before go as
/// that comes: there a token let go does not say that the program has had the
/// offer.
///
/// Its end runs on any thread, with no lock of the connector's held, and may
/// come after the adaptor's `stop`, after the `start` of a reset, and after the
/// provider's object has gone: so a token owns what it uses. Its end may
/// neither block nor fail. It may make a setting and a `try_send`, on any
/// channel of the run, and no `send_blocking`.
using token = std::shared_ptr<void>;

/// The connector of a channel with a result type R: D is the C++ type of
/// `delta<R>`, which for a scalar, a `result` and an `atomic<V>` is the value
/// (CSVC-20, item 4).
template <class D>
class connector : public link {
  public:
    /// Offers `delta`, and returns at once: whether it was accepted. One is
    /// refused where `max_pending` arrivals wait (CSVC-2), and by a closed
    /// channel. `with` is let go as `token` says.
    [[nodiscard]] virtual bool try_send(D delta, token with = {}) = 0;

    /// Offers `delta`, and waits for room, the offer that has waited longest
    /// served first (CSVC-2). It returns having done nothing where the channel
    /// is closed, or closes while it waits (CSVC-31). On a thread on which the
    /// run is calling the adaptor it throws `std::logic_error`. `with` is kept
    /// while the offer waits, and let go as `token` says.
    virtual void send_blocking(D delta, token with = {}) = 0;

  protected:
    connector() = default;
    ~connector() = default;
};

} // namespace hglrt
