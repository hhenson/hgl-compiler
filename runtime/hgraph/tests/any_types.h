// The types that several tests of `any` box, each written as the compiler writes a
// struct. The tests are several files, as one compile of them all takes 2.4 GB under
// the sanitizers.
#pragma once

#include <hglrt/any.h>
#include <hglrt/collections.h>
#include <hglrt/failure.h>
#include <hglrt/parent_order.h>

#include <doctest/doctest.h>

#include <array>
#include <string_view>
#include <tuple>
#include <type_traits>

namespace hglrt_any_test {

using hglrt::any;
using hglrt::f64;
using hglrt::i64;

struct BoxedField {
    any value;

    friend bool operator==(const BoxedField&, const BoxedField&) = default;
};

struct StableCyclicB;

struct StableCyclicA {
    hglrt::recursive<StableCyclicB> b;

    friend bool operator==(const StableCyclicA&, const StableCyclicA&) = default;
};

struct StableCyclicB {
    hglrt::recursive<StableCyclicA> a;
    i64 n = 0;

    friend bool operator==(const StableCyclicB&, const StableCyclicB&) = default;
};

template <int Level, int Branch, bool WithFloat>
struct Diamond;

template <bool WithFloat>
struct Diamond<0, 0, WithFloat> {
    std::conditional_t<WithFloat, f64, i64> leaf = {};

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

template <bool WithFloat>
struct Diamond<0, 1, WithFloat> {
    i64 leaf = 0;

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

template <int Level, int Branch, bool WithFloat>
struct Diamond {
    hglrt::list<Diamond<Level - 1, 0, WithFloat>> left;
    hglrt::list<Diamond<Level - 1, 1, WithFloat>> right;

    friend bool operator==(const Diamond&, const Diamond&) = default;
};

} // namespace hglrt_any_test

template <bool WithFloat>
struct hglrt::fields<hglrt_any_test::Diamond<0, 0, WithFloat>> {
    static constexpr auto members = std::tuple{&hglrt_any_test::Diamond<0, 0, WithFloat>::leaf};
};

template <bool WithFloat>
struct hglrt::fields<hglrt_any_test::Diamond<0, 1, WithFloat>> {
    static constexpr auto members = std::tuple{&hglrt_any_test::Diamond<0, 1, WithFloat>::leaf};
};

template <int Level, int Branch, bool WithFloat>
struct hglrt::fields<hglrt_any_test::Diamond<Level, Branch, WithFloat>> {
    static constexpr auto members = std::tuple{&hglrt_any_test::Diamond<Level, Branch, WithFloat>::left,
                                               &hglrt_any_test::Diamond<Level, Branch, WithFloat>::right};
};

template <int Level, int Branch, bool WithFloat>
struct std::hash<hglrt_any_test::Diamond<Level, Branch, WithFloat>> {
    std::size_t operator()(const hglrt_any_test::Diamond<Level, Branch, WithFloat>& value) const {
        return ::hglrt::hash_of(value);
    }
};

template <>
struct hglrt::fields<hglrt_any_test::StableCyclicA> {
    static constexpr auto members = std::tuple{&hglrt_any_test::StableCyclicA::b};
};

template <>
struct hglrt::fields<hglrt_any_test::StableCyclicB> {
    static constexpr auto members = std::tuple{&hglrt_any_test::StableCyclicB::a, &hglrt_any_test::StableCyclicB::n};
};

template <>
struct hglrt::type_named<hglrt_any_test::StableCyclicA> {
    static constexpr std::string_view name = "A";
    static constexpr std::array<std::string_view, 1> fields{"b"};
    static constexpr bool delta = false;
};

template <>
struct hglrt::type_named<hglrt_any_test::StableCyclicB> {
    static constexpr std::string_view name = "B";
    static constexpr std::array<std::string_view, 2> fields{"a", "n"};
    static constexpr bool delta = false;
};

template <>
struct std::hash<hglrt_any_test::StableCyclicA> {
    std::size_t operator()(const hglrt_any_test::StableCyclicA& value) const { return ::hglrt::hash_of(value.b); }
};

template <>
struct std::hash<hglrt_any_test::StableCyclicB> {
    std::size_t operator()(const hglrt_any_test::StableCyclicB& value) const {
        return ::hglrt::detail::combined(::hglrt::hash_of(value.a), ::hglrt::hash_of(value.n));
    }
};

template <>
struct hglrt::fields<hglrt_any_test::BoxedField> {
    static constexpr auto members = std::tuple{&hglrt_any_test::BoxedField::value};
};
