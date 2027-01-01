// The one evaluation of the statements of a returning selection's branches and
// of what follows them (continuation.h).
#include "composition.h"

#include <hglrt/capture.h>
#include <hglrt/continuation.h>
#include <hglrt/failure.h>

#include <algorithm>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace hglrt {

namespace {

constexpr const char* wired_otherwise = "a branch is wired twice and makes other calls the second time";

constexpr const char* no_selection = "a continuation is wired outside the selection that it follows";

/// Leaves the wiring of a branch in a rehearsal where its tail begins.
struct TailBegins {};

/// The innermost selection of which a branch is being wired, and no tail, and the
/// innermost branch or tail being wired.
thread_local SharedContinuation* selection = nullptr;
thread_local detail::CallFrame* frame = nullptr;

/// Whether the order of the two calls can show.
bool order_shows(const detail::CallMade& made, WiredCall call, std::string_view key) {
    // A table that is opened shows nowhere, and what its layouts call is not kept here.
    if (made.call == WiredCall::layouts || call == WiredCall::layouts) {
        return false;
    }
    const auto of_store = [](WiredCall one) { return one <= WiredCall::put; };
    if (of_store(made.call) && of_store(call)) {
        return made.key == key && (made.call == WiredCall::put || call == WiredCall::put);
    }
    return !of_store(made.call) && !of_store(call);
}

/// Whether the order of a call and one that `log` has, at any depth, can show.
bool order_shows(const detail::CallLog& log, WiredCall call, std::string_view key) {
    return std::ranges::any_of(log.calls, [&](const auto& made) { return order_shows(made, call, key); }) ||
           std::ranges::any_of(log.selections, [&](const auto& inner) {
               return order_shows(inner->tail, call, key) ||
                      std::ranges::any_of(inner->own, [&](const auto& own) { return order_shows(own, call, key); });
           });
}

/// What the wiring of a graph notes outside it, put back where the graph is dropped.
class Noted {
  public:
    Noted() {
        for (auto* scope = detail::CaptureWiring::current; scope; scope = scope->outer) {
            watches_.emplace_back(scope, scope->watches.size());
        }
    }
    void put_back() {
        services_.put_back();
        for (const auto& [scope, count] : watches_) {
            scope->watches.resize(count);
        }
    }

  private:
    services::detail::NotedComposition services_{};
    std::vector<std::pair<detail::CaptureWiring*, std::size_t>> watches_{};
};

} // namespace

const std::any* detail::call_made(WiredCall call, std::string_view key) {
    if (frame != nullptr && frame->repeats) {
        const auto& calls = frame->log->calls;
        if (frame->next_call == calls.size() || calls[frame->next_call].call != call ||
            calls[frame->next_call].key != key) {
            fail_uncoded(wired_otherwise);
        }
        return &calls[frame->next_call++].given;
    }
    // The compiler has the branches rehearsed where this could be.
    for (const SharedContinuation* around = selection; around != nullptr; around = around->outer_) {
        const CallLog& tail = around->log_->tail;
        if (tail.complete && order_shows(tail, call, key)) {
            fail_uncoded("a branch makes a call after what follows its `if` or `switch` has made one");
        }
    }
    return nullptr;
}

void detail::keep_call(WiredCall call, std::string_view key, const std::any& given) {
    if (frame != nullptr) {
        frame->log->calls.push_back({call, std::string{key}, given});
    }
}

detail::WiredApart::WiredApart()
    : selection_(std::exchange(selection, nullptr)), frame_(std::exchange(frame, nullptr)),
      continues_(std::exchange(wiring_continues, false)) {}

detail::WiredApart::~WiredApart() {
    selection = selection_;
    frame = frame_;
    wiring_continues = continues_;
}

std::vector<std::shared_ptr<detail::JoinedStruct>>& detail::joined_bindings(std::size_t id) {
    for (const SharedContinuation* of = selection; of != nullptr; of = of->outer_) {
        if (of->id_ == id) {
            return of->log_->bindings;
        }
    }
    fail_uncoded(no_selection);
}

SharedContinuation::SharedContinuation(std::size_t id) : id_(id), outer_(selection) {
    // One that the first wiring did not come to, as its tail began before, is new.
    if (frame != nullptr && frame->next_selection < frame->log->selections.size()) {
        log_ = frame->log->selections[frame->next_selection++];
        repeats_ = true;
    } else {
        log_ = std::make_shared<detail::SelectionLog>();
        if (frame != nullptr) {
            frame->log->selections.push_back(log_);
            ++frame->next_selection;
        }
    }
    selection = this;
    detail::wiring_continues = true;
}

SharedContinuation::~SharedContinuation() {
    selection = outer_;
    detail::wiring_continues = selection != nullptr || frame != nullptr;
}

std::any SharedContinuation::rehearsed(const std::function<std::any()>& wire) {
    Noted noted;
    const std::size_t index = log_->own.size();
    log_->own.emplace_back();
    // Ends however the wiring is left.
    struct Rehearsing {
        bool& flag;
        ~Rehearsing() { flag = false; }
    } const rehearsing{rehearsing_};
    rehearsing_ = true;
    const Own own(*this, index);
    try {
        return wire();
    } catch (const TailBegins&) {
        noted.put_back();
        return {};
    }
}

SharedContinuation::Own::Own(SharedContinuation& of, std::size_t index) : frame_{}, before_(frame) {
    // The calls of a branch that is not rehearsed are those of where the selection stands.
    if (index < of.log_->own.size()) {
        detail::CallLog& log = of.log_->own[index];
        frame_ = {&log, log.complete};
        frame = &frame_;
    }
}

SharedContinuation::Own::~Own() {
    if (frame_.log != nullptr) {
        frame_.log->complete = true;
    }
    frame = before_;
}

struct Recomposition::State {
    std::optional<Noted> noted{std::in_place};
    detail::CallFrame* before = frame;
    bool continues = detail::wiring_continues;
    /// The calls, where no branch or tail around keeps them.
    detail::CallLog own{};
    detail::CallFrame current{};
    /// Where the graph's calls begin in the log that keeps them.
    std::size_t first_call = 0;
    std::size_t first_selection = 0;
};

Recomposition::Recomposition() : state_(std::make_unique<State>()) {
    if (frame == nullptr) {
        state_->current = {&state_->own, false};
        frame = &state_->current;
    }
    state_->first_call = frame->repeats ? frame->next_call : frame->log->calls.size();
    state_->first_selection = frame->next_selection;
    detail::wiring_continues = true;
}

void Recomposition::again() {
    state_->noted->put_back();
    state_->noted.emplace();
    state_->current = {frame->log, true, state_->first_call, state_->first_selection};
    frame = &state_->current;
}

Recomposition::~Recomposition() {
    frame = state_->before;
    detail::wiring_continues = state_->continues;
}

Continuation::Continuation(std::size_t id) : frame_{}, before_(frame), selection_(selection) {
    SharedContinuation* of = selection;
    bool rehearsing = false;
    for (; of != nullptr; of = of->outer_) {
        rehearsing = rehearsing || of->rehearsing_;
        if (of->id_ == id) {
            break;
        }
    }
    if (of == nullptr) {
        fail_uncoded(no_selection);
    }
    if (rehearsing) {
        throw TailBegins{};
    }
    // The tail belongs where the selection stands, and to no branch of it.
    detail::CallLog& tail = of->log_->tail;
    frame_ = {&tail, tail.complete};
    frame = &frame_;
    selection = of->outer_;
}

Continuation::~Continuation() {
    frame_.log->complete = true;
    frame = before_;
    selection = selection_;
}

} // namespace hglrt
