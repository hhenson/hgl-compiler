// The objects of a run's channel instances that an adaptor of HGL serves, and the
// nodes of their status (service_channels.h).
#include <hglrt/service_channels.h>

namespace hglrt::services::detail {

// ---- The call --------------------------------------------------------------------

void LinkBook::receives(Form form) {
    // Of calls in several forms, one takes each arrival.
    form_ = form_ == Form::uncalled || form_ == form ? form : Form::plain;
}

void LinkBook::uncalled() noexcept {
    called_ = false;
    form_ = Form::uncalled;
}

std::uint64_t LinkBook::live(Wake take, datetime now) {
    live_ = Live{++calls_, take, now};
    beside_.at(now);
    return calls_;
}

void LinkBook::stopped(std::uint64_t call) {
    if (live_.has_value() && live_->call == call) {
        live_.reset();
    }
}

bool LinkBook::sends(bool ticked, datetime now) const {
    return live_.has_value() && (ticked || live_->since == now);
}

void LinkBook::close(datetime now) {
    // CSVC-19, item 2: while the call is not live, none schedules a time.
    if (live_.has_value() && pending()) {
        live_->take.at(now + hgraph::MIN_TD);
    }
}

void check_max_burst(i64 max_burst) {
    if (max_burst <= 0) {
        fail_uncoded(std::format("`max_burst` is more than zero, and this is {}", max_burst));
    }
}

// ---- The status ------------------------------------------------------------------

void LinkBook::set(Setting setting, datetime now) {
    // The nodes that deliver the one made a step before may run after this one.
    while (!settings_.empty() && settings_.front().first + hgraph::MIN_TD < now) {
        settings_.pop_front();
    }
    settings_.emplace_back(now, std::move(setting));
    status_.at(now + hgraph::MIN_TD);
    error_.at(now + hgraph::MIN_TD);
}

const LinkBook::Setting* LinkBook::delivered(datetime now) const {
    for (const auto& [made, setting] : settings_) {
        if (made + hgraph::MIN_TD == now) {
            return &setting;
        }
    }
    return nullptr;
}

void Status::eval(InstanceOf<LinkBook> instance, hgraph::DateTime now,
                  hgraph::Out<hgraph::TS<channel_status>> out) {
    if (const auto* setting = instance.value().book->delivered(now); setting != nullptr) {
        out.set(setting->status);
    } else if (!out.valid()) {
        out.set(channel_status::connected);
    }
}

void StatusError::eval(InstanceOf<LinkBook> instance, hgraph::DateTime now, hgraph::Out<hgraph::TS<error>> out) {
    if (const auto* setting = instance.value().book->delivered(now);
        setting != nullptr && setting->failure.has_value()) {
        out.set(*setting->failure);
    }
}

void SetStatus::eval(InstanceOf<LinkBook> instance,
                     hgraph::In<"assigned", hgraph::TS<result<channel_status>>> assigned, hgraph::DateTime now) {
    const result<channel_status> setting = assigned.value();
    if (!setting.has_value()) {
        instance.value().book->set({channel_status::failed, setting.error()}, now);
        return;
    }
    if (*setting == channel_status::failed) {
        fail_uncoded("a channel's status is set to an `ok` of `failed`, which carries no error (SVC-49)");
    }
    instance.value().book->set({*setting}, now);
}

} // namespace hglrt::services::detail
