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
//     continued_.rehearse([&] { return hgraph::compile_subgraph<first>(wiring); });
//     continued_.rehearse([&] { return hgraph::compile_subgraph<second>(wiring); });
//     ... continued_.branch(0, [&] { return hgraph::compile_subgraph<first>(wiring); }) ...
//     ... continued_.branch(1, [&] { return hgraph::compile_subgraph<second>(wiring); }) ...
//
// and in each branch, before the tail, `const hglrt::Continuation continuation_{7};`.
// A rehearsal wires a branch up to its tail, so that all that the branches have of
// their own is evaluated, in order, before the tail is: a call that shows is made
// then, and what fails fails then. A branch with no tail is whole, and its graph is
// kept. Another's graph is dropped and it is wired again, and its calls give what the
// rehearsal's gave. The first tail wired makes its calls, and each copy gives what
// those gave.
//
// A branch that is wired again finds what the selections in it did the first time, so
// they rehearse nothing again: however deep selections stand in branches, a graph is
// wired at most once more for each selection it stands in.
//
// After the selection a `var` is one connection (CTRL-14), whose struct is the one
// that every branch that goes on gives it, or its declared type (TIME-9a.1). The
// rehearsals reach each such branch, so `SettledContinuation` (given_branches.h)
// knows it before the first tail is wired, and each copy asks the same.
//
// A call is kept where making it again shows or may give another value: of the
// store, of `write`, of the wall clock, and of a function of a provider. Any other
// ordinary value is the same each time. The rehearsals are left out where the order
// cannot show.
#pragma once

#include <any>
#include <cstddef>
#include <deque>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

/// A call that wiring makes once. `layouts` is no call of a program: it opens the
/// table of a round (rounds.h), which a branch that is wired again finds as it was.
enum class WiredCall { has, get, put, write, clock, provided, layouts };

class SharedContinuation;

namespace detail {

/// A call made, with the store's key where it has one, and what it gave.
struct CallMade {
    WiredCall call;
    std::string key;
    std::any given;
};

struct SelectionLog;
class JoinedStruct;

/// The calls of a branch's own statements, or of a tail, in the order made, and the
/// returning selections that stand in them. One's calls are in its own log.
struct CallLog {
    std::vector<CallMade> calls{};
    std::vector<std::shared_ptr<SelectionLog>> selections{};
    bool complete = false;
};

/// The calls of the branches of a returning selection, where they are rehearsed, and
/// of what follows them.
struct SelectionLog {
    std::deque<CallLog> own{};
    CallLog tail{};
    /// The struct of each binding that the branches give what follows them, where
    /// that is one of several (given_branches.h).
    std::vector<std::shared_ptr<JoinedStruct>> bindings{};
};

/// Those of the innermost [`SharedContinuation`] of `id`.
[[nodiscard]] std::vector<std::shared_ptr<JoinedStruct>>& joined_bindings(std::size_t id);

/// The wiring of a branch or a tail whose calls `log` keeps, or already has.
struct CallFrame {
    CallLog* log;
    bool repeats;
    std::size_t next_call = 0;
    std::size_t next_selection = 0;
};

/// Whether a returning selection is being wired on this thread. False in a node's
/// hook, whose calls then cost this one read.
inline thread_local bool wiring_continues = false;

/// What the call being made gave when it was made before, and null where this is
/// the first time.
[[nodiscard]] const std::any* call_made(WiredCall call, std::string_view key);
/// Keeps what the call that `call_made` was last asked for gives.
void keep_call(WiredCall call, std::string_view key, const std::any& given);

/// While it lives, what is wired stands in no branch and no tail of the selections
/// around: a layout of a round, which is wired once, wherever a call asks for it
/// (rounds.h). The selections inside it are kept as in any graph.
class WiredApart {
  public:
    WiredApart();
    ~WiredApart();
    WiredApart(const WiredApart&) = delete;
    WiredApart& operator=(const WiredApart&) = delete;

  private:
    SharedContinuation* selection_;
    CallFrame* frame_;
    bool continues_;
};

/// While it lives, the calls made are not kept: those that a kept call makes are part
/// of it, and those of a module constant's value are made at its first read alone.
class CallsNotKept {
  public:
    CallsNotKept() : before_(std::exchange(wiring_continues, false)) {}
    ~CallsNotKept() { wiring_continues = before_; }
    CallsNotKept(const CallsNotKept&) = delete;
    CallsNotKept& operator=(const CallsNotKept&) = delete;

  private:
    bool before_;
};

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
        {
            const CallsNotKept being_made;
            make();
        }
        keep_call(call, key, {});
    } else {
        Given given = [&] {
            const CallsNotKept being_made;
            return make();
        }();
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

/// The value of a module constant (UNIT-13), which `make` evaluates at its first read.
/// Of the copies of a tail only the first has that read, so its calls are none of the
/// copy's: the next copy would take them for its own.
template <class Make>
[[nodiscard]] std::invoke_result_t<Make> module_constant(Make make) {
    const detail::CallsNotKept unkept;
    return make();
}

/// The branches of a returning selection and what follows it, while they are wired.
class SharedContinuation {
  public:
    /// `id` tells it from the selections it is wired in.
    explicit SharedContinuation(std::size_t id);
    ~SharedContinuation();
    SharedContinuation(const SharedContinuation&) = delete;
    SharedContinuation& operator=(const SharedContinuation&) = delete;

    /// Evaluates the next branch's own statements: `wire` gives its graph, and is left
    /// where the tail begins. Does nothing where the selection is wired again.
    template <class Wire>
    void rehearse(Wire wire) {
        if (!repeats_) {
            whole_.push_back(rehearsed([&] { return std::any{wire()}; }));
        }
    }

    /// The graph of the branch `index`, of those rehearsed, which `wire` gives where
    /// the rehearsal did not wire it whole.
    template <class Wire>
    std::invoke_result_t<Wire> branch(std::size_t index, Wire wire) {
        if (index < whole_.size() && whole_[index].has_value()) {
            return std::any_cast<std::invoke_result_t<Wire>>(std::exchange(whole_[index], {}));
        }
        const Own own(*this, index);
        return wire();
    }

  private:
    friend class Continuation;
    friend const std::any* detail::call_made(WiredCall, std::string_view);
    friend std::vector<std::shared_ptr<detail::JoinedStruct>>& detail::joined_bindings(std::size_t);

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

    /// What `wire` gives, or nothing where it reaches the tail.
    std::any rehearsed(const std::function<std::any()>& wire);

    std::size_t id_;
    SharedContinuation* outer_;
    std::shared_ptr<detail::SelectionLog> log_;
    std::vector<std::any> whole_{};
    bool repeats_ = false;
    bool rehearsing_ = false;
};

/// While it lives, a graph is wired that may be dropped and wired again: what its
/// first wiring gives can say what it has to be given (ordered_reduce.h). Its calls
/// are made once, and each later wiring gives what those gave.
class Recomposition {
  public:
    Recomposition();
    ~Recomposition();
    Recomposition(const Recomposition&) = delete;
    Recomposition& operator=(const Recomposition&) = delete;

    /// Drops the graph wired last. The next one stands for it.
    void again();

  private:
    struct State;
    std::unique_ptr<State> state_;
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
    SharedContinuation* selection_;
};

} // namespace hglrt
