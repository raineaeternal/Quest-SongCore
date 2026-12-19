#pragma once

#include "logging.hpp"

#include <exception>
#include <type_traits>

/// @brief runs what Rust called. An exception must not unwind into Rust, which aborts, so it is logged.
/// @return a default value if it threw
template <typename F>
static auto Guard(char const* what, F&& function) -> decltype(function()) {
    try {
        return function();
    } catch (std::exception const& e) {
        ERROR("{} failed: {}", what, e.what());
    } catch (...) {
        ERROR("{} failed with an unknown error", what);
    }
    if constexpr (!std::is_void_v<decltype(function())>) return {};
}
