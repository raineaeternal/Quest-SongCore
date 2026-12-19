// The C++ API over state that Rust owns, see rust/songcore_qmod/src/api.rs.
// The API hands out spans of std types and events, so C++ keeps copies of the
// lists and runs the events whenever Rust reports a change.

#include "SongCore.hpp"
#include "Utils/Guard.hpp"
#include "songcore_bridge.h"
#include "songcore_rs.h"

#include <string>
#include <string_view>
#include <vector>

namespace SongCore::API {
    namespace Capabilities {
        static unordered_event_callback<std::string_view, CapabilityEventKind> _capabilitiesUpdated;
        static std::vector<std::string> _registeredCapabilities;

        void RegisterCapability(std::string_view capability) {
            songcore_rs_capability_register(capability.data(), capability.size());
        }

        void UnregisterCapability(std::string_view capability) {
            songcore_rs_capability_unregister(capability.data(), capability.size());
        }

        bool IsCapabilityRegistered(std::string_view capability) {
            return songcore_rs_capability_is_registered(capability.data(), capability.size());
        }

        std::span<const std::string> GetRegisteredCapabilities() {
            return _registeredCapabilities;
        }

        unordered_event_callback<std::string_view, CapabilityEventKind>& GetCapabilitiesUpdatedEvent() {
            return _capabilitiesUpdated;
        }
    }

    namespace PlayButton {
        static std::vector<PlayButtonDisablingModInfo> _disablingModInfos;
        static unordered_event_callback<std::span<PlayButtonDisablingModInfo const>> _playButtonDisablingModsChangedEvent;

        void DisablePlayButton(std::string modID, std::string reason) {
            songcore_rs_play_button_disable(modID.data(), modID.size(), reason.data(), reason.size());
        }

        void EnablePlayButton(std::string modID) {
            songcore_rs_play_button_enable(modID.data(), modID.size());
        }

        unordered_event_callback<std::span<PlayButtonDisablingModInfo const>>& GetPlayButtonDisablingModsChangedEvent() {
            return _playButtonDisablingModsChangedEvent;
        }

        std::span<PlayButtonDisablingModInfo const> GetPlayButtonDisablingModInfos() {
            return _disablingModInfos;
        }
    }
}

extern "C" {
// Rust holds its lock on the capabilities during this call.
void sc_capability_changed(char const* capability, size_t length, char const* sanitized, size_t sanitized_length, bool registered) {
    using namespace SongCore::API::Capabilities;
    Guard("Updating the capabilities", [&] {
        std::string_view name(sanitized, sanitized_length);
        if (registered) _registeredCapabilities.emplace_back(name);
        else std::erase(_registeredCapabilities, name);
        _capabilitiesUpdated.invoke({capability, length}, registered ? CapabilityEventKind::Registered : CapabilityEventKind::Unregistered);
    });
}

void sc_play_button_changed(sc_disabling_mod const* mods, size_t count) {
    using namespace SongCore::API::PlayButton;
    Guard("Updating the play button", [&] {
        _disablingModInfos.clear();
        for (auto& mod : std::span(mods, count)) {
            _disablingModInfos.push_back({{mod.mod_id, mod.mod_id_length}, {mod.reason, mod.reason_length}});
        }
        _playButtonDisablingModsChangedEvent.invoke(_disablingModInfos);
    });
}
}
