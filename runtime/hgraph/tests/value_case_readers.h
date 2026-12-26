// Read the scalar counts used by the shared formatting and value-pair fixtures.
#pragma once

#include "case_numbers.h"

#include <hglrt/values.h>

#include <chrono>
#include <string_view>

namespace value_cases {

using hglrt_test::number_in;

// TYPE-2. Dates count epoch days. The other fixtures count microseconds.
inline hglrt::date date_of(std::string_view days) {
    return hglrt::date{std::chrono::sys_days{std::chrono::days{number_in<int>(days, 10)}}};
}

inline hglrt::duration micros_of(std::string_view count) {
    return hglrt::duration{number_in<hglrt::i64>(count, 10)};
}

inline hglrt::time time_of(std::string_view count) {
    return hglrt::time{micros_of(count).count()};
}

inline hglrt::datetime datetime_of(std::string_view count) {
    return hglrt::datetime{micros_of(count)};
}

inline hglrt::civil_datetime civil_datetime_of(std::string_view count) {
    return hglrt::civil_datetime::from_epoch_microseconds(micros_of(count).count());
}

} // namespace value_cases
