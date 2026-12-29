// What follows a returning `if` or `switch` over a connection, in wiring
// (CTRL-5, FN-3).
//
// Each branch is a graph of its own (control.h), and a branch that goes on holds
// the statements that follow, the tail, as the end of its graph. Several branches
// may hold a copy. Wiring evaluates each statement once and in the order written:
// what each branch has of its own, and then the tail. hgraph wires a whole branch
// at a time, so the compiler writes
//
//     hglrt::SharedContinuation continued_{7};
//     continued_.rehearse([&] { (void)hgraph::compile_subgraph<first>(wiring); });
//     continued_.rehearse([&] { (void)hgraph::compile_subgraph<second>(wiring); });
//     ... continued_.branch(0, [&] { return hgraph::compile_subgraph<first>(wiring); }) ...
//     ... continued_.branch(1, [&] { return hgraph::compile_subgraph<second>(wiring); }) ...
//
// and in each branch, before the tail, `const hglrt::Continuation continuation_{7};`.
// A rehearsal wires a branch up to its tail and drops the graph, so that every
// branch's own calls are made, in order, before the tail's first one. The branch is
// then wired again, and its calls give what the rehearsal's gave. The first tail
// wired makes its calls, and each copy gives what those gave.
//
// Only a call that can be told from its absence is kept: of the store, of `write`,
// and of a function of a provider. Any other ordinary value is the same each time.
// The rehearsals are left out where no branch after the first that goes on has such
// a call.
#pragma once

#include <any>
#include <cstddef>
#include <deque>
#include <functional>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// A call that wiring makes once.
enum class WiredCall { has, get, put, write, provided };

namespace detail {

/// A call made, with the store's key where it has one, and what it gave.
struct CallMade {
    WiredCall call;
    std::string key;
    std::any given;
};

/// The calls of a branch's own statements, or of a tail, in the order made.
struct CallLog {
    std::vector<CallMade> calls{};
    bool complete = false;
};

/// The wiring of a branch or a tail whose calls `log` keeps, or already has.
struct CallFrame {
    CallLog* log;
    bool repeats;
    CallFrame* outer;
    std::size_t next = 0;
};

/// Whether a returning selection is being wired on this thread. False in a node's
/// hook, whose calls then cost this one read.
inline thread_local bool wiring_continues = false;

/// What the call being made gave when it was made before, and null where this is
/// the first time.
[[nodiscard]] const std::any* call_made(WiredCall call, std::string_view key);
/// Keeps what the call that `call_made` was last asked for gives.
void keep_call(WiredCall call, std::string_view key, const std::any& given);

/// What `make` gives, which is called unless wiring has made this call before.
template <class Make>
std::invoke_result_t<Make> wired_call(WiredCall call, std::string_view key, Make make) {
    using Given = std::invoke_result_t<Make>;
    if (!wiring_continues) {
        return make();
    }
    if (const std::any* const given = call_made(call, key)) {
        if constexpr (std::is_void_v<Given>) {
            return;
        } else {
            return std::any_cast<Given>(*given);
        }
    }
    if constexpr (std::is_void_v<Given>) {
        make();
        keep_call(call, key, {});
    } else {
        Given given = make();
        keep_call(call, key, given);
        return given;
    }
}

template <auto Function, class Signature = decltype(Function)>
struct Provided;
template <auto Function, class Result, class... Parameters, bool NoExcept>
struct Provided<Function, Result (*)(Parameters...) noexcept(NoExcept)> {
    Result operator()(Parameters... parameters) const {
        // What it writes to a place given to it is not kept.
        constexpr bool assigns =
            ((std::is_lvalue_reference_v<Parameters> && !std::is_const_v<std::remove_reference_t<Parameters>>) || ...);
        if constexpr (assigns || std::is_reference_v<Result>) {
            return Function(static_cast<Parameters&&>(parameters)...);
        } else {
            return wired_call(WiredCall::provided, {},
                              [&] { return Function(static_cast<Parameters&&>(parameters)...); });
        }
    }
};

} // namespace detail

/// The function `Function` of a provider, as generated code calls it (NATIVE-7).
template <auto Function>
inline constexpr detail::Provided<Function> provided{};

/// The branches of a returning selection and what follows it, while they are wired.
class SharedContinuation {
  public:
    /// `id` tells it from the selections it is wired in.
    explicit SharedContinuation(std::size_t id);
    ~SharedContinuation();
    SharedContinuation(const SharedContinuation&) = delete;
    SharedContinuation& operator=(const SharedContinuation&) = delete;

    /// Makes the calls of the next branch's own statements: `wire` wires it, and
    /// is left where the tail begins.
    void rehearse(const std::function<void()>& wire);

    /// What `wire` gives, the graph of the branch `index`, of those rehearsed.
    template <class Wire>
    auto branch(std::size_t index, Wire wire) {
        const Own own(*this, index);
        return wire();
    }

  private:
    friend class Continuation;
    friend const std::any* detail::call_made(WiredCall, std::string_view);

    class Own {
      public:
        Own(SharedContinuation& of, std::size_t index);
        ~Own();
        Own(const Own&) = delete;
        Own& operator=(const Own&) = delete;

      private:
        detail::CallFrame frame_;
        detail::CallFrame* before_;
    };

    std::size_t id_;
    SharedContinuation* outer_;
    /// The branch or the tail that the selection itself is wired in.
    detail::CallFrame* within_;
    std::deque<detail::CallLog> own_{};
    detail::CallLog tail_{};
    bool rehearsing_ = false;
};

/// A copy of the tail of the innermost [`SharedContinuation`] of `id`, from its
/// first statement to its end.
class Continuation {
  public:
    explicit Continuation(std::size_t id);
    ~Continuation();
    Continuation(const Continuation&) = delete;
    Continuation& operator=(const Continuation&) = delete;

  private:
    detail::CallFrame frame_;
    detail::CallFrame* before_;
};

} // namespace hglrt
