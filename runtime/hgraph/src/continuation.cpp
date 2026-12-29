// The one evaluation of the statements of a returning selection's branches and
// of what follows them (continuation.h).
#include "composition.h"

#include <hglrt/capture.h>
#include <hglrt/continuation.h>
#include <hglrt/failure.h>

#include <algorithm>
#include <utility>
#include <vector>

namespace hglrt {

namespace {

/// Leaves the wiring of a branch in a rehearsal where its tail begins.
struct TailBegins {};

/// The innermost selection, and the innermost branch or tail, being wired.
thread_local SharedContinuation* selection = nullptr;
thread_local detail::CallFrame* frame = nullptr;

/// Whether the two calls can be told apart by their order.
bool order_shows(const detail::CallMade& made, WiredCall call, std::string_view key) {
    const auto of_store = [](WiredCall one) { return one <= WiredCall::put; };
    if (of_store(made.call) && of_store(call)) {
        return made.key == key && (made.call == WiredCall::put || call == WiredCall::put);
    }
    return !of_store(made.call) && !of_store(call);
}

/// What a rehearsal notes outside the graph it drops, put back as it ends.
class Dropped {
  public:
    Dropped() {
        for (auto* scope = detail::CaptureWiring::current; scope; scope = scope->outer) {
            watches_.emplace_back(scope, scope->watches.size());
        }
    }
    ~Dropped() {
        for (const auto& [scope, count] : watches_) {
            scope->watches.resize(count);
        }
    }
    Dropped(const Dropped&) = delete;
    Dropped& operator=(const Dropped&) = delete;

  private:
    services::detail::DroppedComposition services_{};
    std::vector<std::pair<detail::CaptureWiring*, std::size_t>> watches_{};
};

} // namespace

const std::any* detail::call_made(WiredCall call, std::string_view key) {
    CallFrame* source = frame;
    while (source != nullptr && !source->repeats) {
        source = source->outer;
    }
    if (source != nullptr) {
        auto& calls = source->log->calls;
        if (source->next == calls.size() || calls[source->next].call != call || calls[source->next].key != key) {
            fail_uncoded("a branch is wired twice and makes other calls the second time");
        }
        const std::any& given = calls[source->next++].given;
        for (CallFrame* inner = frame; inner != source; inner = inner->outer) {
            inner->log->calls.push_back({call, std::string{key}, given});
        }
        return &given;
    }
    // The compiler has the branches rehearsed where this could be.
    for (const SharedContinuation* around = selection; around != nullptr; around = around->outer_) {
        bool in_tail = false;
        for (const CallFrame* inner = frame; inner != nullptr; inner = inner->outer) {
            in_tail = in_tail || inner->log == &around->tail_;
        }
        if (!in_tail && around->tail_.complete &&
            std::ranges::any_of(around->tail_.calls, [&](const CallMade& made) { return order_shows(made, call, key); })) {
            fail_uncoded("a branch makes a call after what follows its `if` or `switch` has made one");
        }
    }
    return nullptr;
}

void detail::keep_call(WiredCall call, std::string_view key, const std::any& given) {
    for (CallFrame* inner = frame; inner != nullptr; inner = inner->outer) {
        inner->log->calls.push_back({call, std::string{key}, given});
    }
}

SharedContinuation::SharedContinuation(std::size_t id) : id_(id), outer_(selection), within_(frame) {
    selection = this;
    detail::wiring_continues = true;
}

SharedContinuation::~SharedContinuation() {
    selection = outer_;
    detail::wiring_continues = selection != nullptr;
}

void SharedContinuation::rehearse(const std::function<void()>& wire) {
    const Dropped dropped;
    const std::size_t index = own_.size();
    own_.emplace_back();
    // Put back however the wiring is left.
    struct Rehearsing {
        bool& flag;
        ~Rehearsing() { flag = false; }
    } const rehearsing{rehearsing_};
    rehearsing_ = true;
    const Own own(*this, index);
    try {
        wire();
    } catch (const TailBegins&) {
    }
}

SharedContinuation::Own::Own(SharedContinuation& of, std::size_t index)
    : frame_{&of.own_.at(index), of.own_.at(index).complete, of.within_}, before_(std::exchange(frame, &frame_)) {}

SharedContinuation::Own::~Own() {
    frame_.log->complete = true;
    frame = before_;
}

Continuation::Continuation(std::size_t id) : frame_{}, before_(frame) {
    SharedContinuation* of = selection;
    bool rehearsing = false;
    for (; of != nullptr; of = of->outer_) {
        rehearsing = rehearsing || of->rehearsing_;
        if (of->id_ == id) {
            break;
        }
    }
    if (of == nullptr) {
        fail_uncoded("a continuation is wired outside the selection that it follows");
    }
    if (rehearsing) {
        throw TailBegins{};
    }
    // The tail belongs where the selection stands, and to no branch of it.
    frame_ = {&of->tail_, of->tail_.complete, of->within_};
    frame = &frame_;
}

Continuation::~Continuation() {
    frame_.log->complete = true;
    frame = before_;
}

} // namespace hglrt
