// The layouts of a round of a dispatch (rounds.h).
#include <hglrt/capture.h>
#include <hglrt/composing.h>
#include <hglrt/failure.h>
#include <hglrt/rounds.h>
#include <hglrt/services.h>

#include <format>
#include <set>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

namespace {

/// The table whose layout is being wired on this thread, the innermost.
thread_local std::shared_ptr<Layouts> wired_table;

/// Has `table` be that one while it lives.
class WiredTable {
  public:
    explicit WiredTable(std::shared_ptr<Layouts> table) : around_(std::exchange(wired_table, std::move(table))) {}
    ~WiredTable() { wired_table = std::move(around_); }
    WiredTable(const WiredTable&) = delete;
    WiredTable& operator=(const WiredTable&) = delete;

  private:
    std::shared_ptr<Layouts> around_;
};

} // namespace

std::size_t Layouts::refer(std::string_view arm, std::any values, Same same, Make make, std::source_location where) {
    const auto chosen = [&](std::size_t number) {
        if (making_) {
            laid_[*making_].chooses.insert(number);
        }
        return number;
    };
    for (std::size_t number = 0; number < laid_.size(); ++number) {
        if (laid_[number].arm == arm && same(laid_[number].values, values)) {
            return chosen(number);
        }
    }
    if (laid_.size() >= bound_) {
        fail(codes::graph_instance_limit,
             std::format("the calls of a dispatch on a part ask for more than {} graphs, each for other values", bound_),
             where);
    }
    laid_.push_back({std::string{arm}, std::move(values), std::move(make), std::nullopt});
    return chosen(laid_.size() - 1);
}

void Layouts::lay_out(hgraph::Wiring& wiring) {
    if (again_) {
        again_();
        if (made_ == laid_.size()) {
            return;
        }
    }
    const WiredTable table{shared_from_this()};
    const WiredApart apart;
    // SVC-13, ERR-8: what the layouts note is told from what is noted already.
    // Each captured part around is given the same watches.
    CaptureWiring* const part = CaptureWiring::current;
    around_ = part;
    const std::size_t watched = part == nullptr ? 0 : part->watches.size();
    const auto run = services::detail::composing();
    std::set<std::string, std::less<>> before;
    if (run) {
        before = std::exchange(run->in_children, {});
    }
    std::set<std::string, std::less<>> clients;
    // A layout that is made may add others, and move the ones there are.
    while (made_ < laid_.size()) {
        const CountedAfresh counted;
        const Make make = std::exchange(laid_[made_].make, {});
        making_ = made_;
        hgraph::CompiledSubGraph graph = make(wiring);
        making_.reset();
        // hgraph gives a branch made as it is chosen no more inputs than the
        // `switch_` has. The compiler refuses what would need one.
        if (!graph.captured_inputs.empty() || !graph.external_service_inputs.empty()) {
            throw std::logic_error("hglrt: a layout of a round takes a connection of the graph around");
        }
        Layout& made = laid_[made_++];
        made.graph = std::move(graph);
        if (run) {
            made.clients = std::exchange(run->in_children, {});
            clients.insert(made.clients.begin(), made.clients.end());
        }
    }
    if (run) {
        run->in_children = clients;
        run->in_children.merge(before);
    }
    for (const Watched& watch : watched_) {
        watch.read->call = reads(watch.chosen, watch.feed);
    }
    std::vector<CaptureWiring::Watch> watches;
    if (part != nullptr) {
        watches.assign(part->watches.begin() + static_cast<std::ptrdiff_t>(watched), part->watches.end());
    }
    // CTRL-5: the graph around may be dropped and wired again, with this table. What
    // it had noted is then taken back (`Noted`, continuation.cpp).
    again_ = [clients = std::move(clients), watches = std::move(watches)] {
        for (const std::string& name : clients) {
            services::detail::note_in_child(name);
        }
        for (auto* scope = CaptureWiring::current; scope != nullptr; scope = scope->outer) {
            scope->watches.insert(scope->watches.end(), watches.begin(), watches.end());
        }
    };
}

void Layouts::watch(std::initializer_list<std::string_view> names, const std::vector<std::size_t>& chosen) {
    if (CaptureWiring::current == around_) {
        return;
    }
    const auto run = services::detail::composing();
    for (const std::string_view name : names) {
        const auto at = run->instances.find(name);
        if (at == run->instances.end() || !at->second.watch_chosen) {
            continue;
        }
        const auto read = std::make_shared<services::detail::Chosen>();
        watched_.push_back({std::string{name}, chosen, read});
        for (auto* scope = CaptureWiring::current; scope != around_; scope = scope->outer) {
            scope->watches.push_back(at->second.watch_chosen(read));
        }
    }
}

bool Layouts::reads(std::vector<std::size_t> chosen, std::string_view service) const {
    std::set<std::size_t> seen;
    while (!chosen.empty()) {
        const std::size_t number = chosen.back();
        chosen.pop_back();
        if (!seen.insert(number).second) {
            continue;
        }
        const Layout& layout = laid_.at(number);
        if (layout.clients.contains(service)) {
            return true;
        }
        chosen.insert(chosen.end(), layout.chooses.begin(), layout.chooses.end());
    }
    return false;
}

const hgraph::CompiledSubGraph& Layouts::graph(std::size_t number) const {
    const auto& graph = laid_.at(number).graph;
    if (!graph) {
        throw std::logic_error("hglrt: a layout of a round is chosen and was not laid out");
    }
    return *graph;
}

std::shared_ptr<Layouts> Layouts::current() {
    if (wired_table == nullptr) {
        throw std::logic_error("hglrt: a call on a round is wired outside its layouts");
    }
    return wired_table;
}

} // namespace detail

Round Round::into(std::size_t bound) {
    return Round{detail::wired_call(WiredCall::layouts, {}, [&] { return std::make_shared<detail::Layouts>(bound); }),
                 true};
}

} // namespace hglrt
