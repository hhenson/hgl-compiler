// What the connector_run and connector_calls_run tests share: the run and what it saw,
// and providers written by hand as an author writes them. The tests are two files, as
// one compile of them all takes 1.8 GB under the sanitizers.
#pragma once

#include <hglrt/channel_calls.h>
#include <hglrt/channels.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/runtime/executor.h>

#include <atomic>
#include <chrono>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace hglrt_connector_run_test {

using hglrt::channel_status;
using hglrt::datetime;
using hglrt::error;
using hglrt::i64;
using hglrt::str;
using hglrt::channels::Adaptors;
using hglrt::channels::Channel;
using hglrt::testing::Bounds;
using hglrt::testing::Mode;
using hgraph::Port;
using hgraph::TS;
using namespace std::chrono_literals;

namespace channels = hglrt::channels;

/// What the test under way saw, in order: the instant and the text of each
/// publication of a named connection, and the calls of its adaptors.
struct Seen {
    struct Entry {
        datetime at;
        std::string text;
    };
    std::vector<Entry> entries;
    /// The entry whose publication stops the run.
    std::string last;

    [[nodiscard]] std::vector<std::string> texts(const std::string& of = "") const {
        std::vector<std::string> out;
        for (const Entry& entry : entries) {
            if (entry.text.starts_with(of)) {
                out.push_back(entry.text);
            }
        }
        return out;
    }
    [[nodiscard]] datetime at(const std::string& text) const {
        for (const Entry& entry : entries) {
            if (entry.text == text) {
                return entry.at;
            }
        }
        FAIL("never seen: " << text);
        return {};
    }
};

inline Seen* seen = nullptr;

/// Writes each publication of `value` to `seen`, as `name value`, with its
/// node's `start` and `stop`.
template <class T>
struct See {
    static constexpr auto name = "test::see";

    static void start(hgraph::Scalar<"name", str> name, hgraph::DateTime now) {
        seen->entries.push_back({now, "node " + name.value() + " start"});
    }
    static void eval(hgraph::In<"value", TS<T>> value, hgraph::Scalar<"name", str> name,
                     hgraph::DateTime now, hgraph::EngineControlView engine) {
        seen->entries.push_back({now, name.value() + " " + hglrt::text_of(value.value())});
        if (seen->entries.back().text == seen->last) {
            engine.request_stop();
        }
    }
    static void stop(hgraph::Scalar<"name", str> name, hgraph::DateTime now) {
        seen->entries.push_back({now, "node " + name.value() + " stop"});
    }
};

template <class T>
void see(hgraph::Wiring& wiring, const char* name, const Port<TS<T>>& value) {
    hgraph::wire<See<T>>(wiring, value, str{name});
}

/// Publishes `values`, each at its time after the run's start: the inputs of a
/// test, whose cycles are so scheduled one smallest step after another.
struct Plan {
    static constexpr auto name = "test::plan";
    static constexpr bool schedule_on_start = true;
    using Items = hglrt::testing::Recorded<i64>;

    static void eval(hgraph::Scalar<"items", Items> items, hgraph::DateTime now,
                     hgraph::NodeScheduler scheduler, hgraph::Out<TS<i64>> out) {
        for (const auto& [at, value] : items.value()) {
            if (at == now) {
                out.set(value);
            } else if (at > now) {
                scheduler.schedule(at);
                return;
            }
        }
    }
};

inline Port<TS<i64>> plan(hgraph::Wiring& wiring, datetime start,
                   const std::vector<std::pair<std::chrono::microseconds, i64>>& values) {
    Plan::Items items;
    for (const auto& [after, value] : values) {
        items.emplace_back(start + after, value);
    }
    return hgraph::wire<Plan>(wiring, items);
}

/// Runs `entry` in real time, for at most the time a run that hangs is given.
inline void run(const hglrt::testing::Entry& entry, Bounds bounds = {.length = 60s}) {
    (void)hglrt::testing::run(entry, bounds, Mode::real_time);
}

/// The error with which `entry`'s run fails.
inline error failure_of(const hglrt::testing::Entry& entry) {
    try {
        run(entry);
    } catch (const std::exception& failure) {
        const auto carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        return *carried;
    }
    FAIL("the run did not fail");
    return {};
}

/// `export channel file_input() -> result<str?, error>` and
/// `export native adaptor file_reader{file_name: str, follow: bool = false}
/// serves file_input`, as in the module's header.
struct file_reader_hgl {
    struct options {
        hgraph::Str file_name_hgl;
        hgraph::Bool follow_hgl;
    };
    using connector = hglrt::connector<hglrt::result<std::optional<hgraph::Str>>>;

    static std::unique_ptr<file_reader_hgl> make(const options& given, connector& out);

    virtual ~file_reader_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
};

/// As the author writes it: a thread that reads, which the object's end joins.
class Reader final : public file_reader_hgl {
  public:
    Reader(options given, connector& out) : given_(std::move(given)), out_(out) {}

    void start() override {
        out_.set_status(channel_status::connecting);
        reading_ = std::jthread([this] {
            out_.set_status(channel_status::connected);
            for (int line = 1; line <= 3; ++line) {
                out_.send_blocking(given_.file_name_hgl + ":" + std::to_string(line));
            }
            out_.send_blocking(std::unexpected(hglrt::make_error("the file is short", "file.short")));
            out_.send_blocking(std::nullopt);
            // It never ends, and waits for room until `stop` closes the channel.
            while (!stopped_) {
                out_.send_blocking("more");
            }
        });
    }
    void stop() override { stopped_ = true; }

  private:
    const options given_;
    connector& out_;
    std::atomic<bool> stopped_{false};
    std::jthread reading_;
};

inline std::unique_ptr<file_reader_hgl> file_reader_hgl::make(const options& given, connector& out) {
    return std::make_unique<Reader>(given, out);
}

/// A provider of `channel wire(send: i64) -> i64` whose calls do what the test
/// says, on the run's thread.
struct wire_hgl {
    struct options {};
    using connector = hglrt::connector<i64>;
    static std::unique_ptr<wire_hgl> make(const options&, connector& out) {
        return std::make_unique<wire_hgl>(out);
    }
    explicit wire_hgl(connector& given) : out(given) {}

    void start() { said("start"), on_start(out); }
    void stop() { said("stop"), on_stop(out); }
    void on_input(const i64& value) { said("given " + std::to_string(value)), on_value(out, value); }

    static void said(const std::string& what) { seen->entries.push_back({{}, "adaptor " + what}); }

    connector& out;
    static inline std::function<void(connector&)> on_start;
    static inline std::function<void(connector&)> on_stop;
    static inline std::function<void(connector&, i64)> on_value;
};

/// One run of `wire`, and what it saw.
struct Wire {
    Seen saw;
    Adaptors adaptors;
    Channel<wire_hgl>& channel;

    explicit Wire(channels::Settings settings = {})
        : channel(adaptors.bind<wire_hgl>({}, named(std::move(settings)))) {
        seen = &saw;
        current = &channel;
        wire_hgl::on_start = [](auto&) {};
        wire_hgl::on_stop = [](auto&) {};
        wire_hgl::on_value = [](auto&, i64) {};
    }

    /// Wires the wake, the status and its error, both seen.
    Port<TS<i64>> wake(hgraph::Wiring& wiring) {
        const auto woken = adaptors.wake(wiring, channel);
        see(wiring, "status", channels::status(wiring, woken, channel));
        see(wiring, "error", channels::status_error(wiring, woken, channel));
        return woken;
    }

    /// The channel of the run, which a child's `compose` reads.
    static inline Channel<wire_hgl>* current = nullptr;

  private:
    static channels::Settings named(channels::Settings settings) {
        settings.names = {"wire_client", "wire", "venue"};
        return settings;
    }
};

} // namespace hglrt_connector_run_test
