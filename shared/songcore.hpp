#pragma once

// C++ bindings over SongCore's C ABI. Text is UTF-8 and crosses as
// std::string_view (borrowed like the ABI's) or std::string (when the query
// copies it out); StringW and the game's types appear only where the value
// is one, like BeatmapKey. Levels given to a callback are borrowed for it,
// as the C headers say.
//
// Every event below is the same shape: the callback lives in a registry
// keyed by a fresh address, the C trampoline carries only that address, and
// the Subscription ends the subscription and the registry entry together.
// The registry is why: an unsubscribe does not promise that a run of the
// event has finished, so a trampoline already in flight must still find a
// callback it copied, and find nothing once it should stop.

#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <type_traits>
#include <unordered_map>
#include <utility>
#include <vector>

#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "GlobalNamespace/BeatmapKey.hpp"
#include "GlobalNamespace/BeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapLevelPack.hpp"
#include "GlobalNamespace/BeatmapLevelsRepository.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "UnityEngine/Sprite.hpp"

#include "songcore.h"

namespace songcore {

/// The ABI's text, borrowed: valid while the call or callback that handed it
/// over runs, as the C headers promise.
inline std::string_view text(songcore_str value) { return {value.data, value.len}; }

/// Ends a subscription and releases its callback. Safe while the event runs:
/// see the file comment.
class Subscription {
public:
    Subscription() = default;
    explicit Subscription(std::function<void()> end) : end(std::move(end)) {}

    Subscription(Subscription&&) noexcept = default;
    Subscription& operator=(Subscription&&) noexcept = default;
    Subscription(Subscription const&) = delete;
    Subscription& operator=(Subscription const&) = delete;
    ~Subscription() { reset(); }

    explicit operator bool() const { return end != nullptr; }

    void reset() {
        if (end) {
            auto const finish = std::move(end);
            end = nullptr;
            finish();
        }
    }

private:
    std::function<void()> end;
};

/// A refresh or deletion in flight. Destroying it stops caring, not the work.
class Completion {
public:
    Completion() = default;
    explicit Completion(songcore_completion* completion) : completion(completion) {}

    Completion(Completion&& other) noexcept : completion(std::exchange(other.completion, nullptr)) {}
    Completion& operator=(Completion&& other) noexcept {
        if (this != &other) {
            release();
            completion = std::exchange(other.completion, nullptr);
        }
        return *this;
    }
    Completion(Completion const&) = delete;
    Completion& operator=(Completion const&) = delete;
    ~Completion() { release(); }

    bool is_done() const { return songcore_completion_is_done(completion); }
    /// Do not call on the main thread.
    void wait() const { songcore_completion_wait(completion); }

private:
    void release() {
        if (completion) {
            songcore_completion_free(completion);
            completion = nullptr;
        }
    }

    songcore_completion* completion = nullptr;
};

/// A held level: one retain, kept until the last copy is gone.
class Level {
public:
    explicit Level(songcore_level const* borrowed) : level(songcore_level_retain(borrowed)) {}

    Level(Level const& other) : level(songcore_level_retain(other.level)) {}
    Level(Level&& other) noexcept : level(std::exchange(other.level, nullptr)) {}
    Level& operator=(Level const& other) {
        if (this != &other) {
            release();
            level = songcore_level_retain(other.level);
        }
        return *this;
    }
    Level& operator=(Level&& other) noexcept {
        if (this != &other) {
            release();
            level = std::exchange(other.level, nullptr);
        }
        return *this;
    }
    ~Level() { release(); }

    /// The ABI's level, for the C functions and callbacks that borrow.
    songcore_level const* get() const { return level; }

    // The ABI hands these out as slices of the held level, alive while it is.
    std::string_view path() const { return text(songcore_level_path(level)); }
    std::string_view id() const { return text(songcore_level_id(level)); }
    /// Empty when the level has no hash.
    std::string_view hash() const { return text(songcore_level_hash(level)); }
    /// The text of the level's Info.dat.
    std::string_view info() const { return text(songcore_level_info(level)); }
    bool is_wip() const { return songcore_level_is_wip(level); }
    /// 2 for a V2 or V3 Info.dat, 4 for V4.
    std::int32_t info_version() const { return songcore_level_info_version(level); }

    GlobalNamespace::BeatmapLevel* beatmap_level() const {
        return reinterpret_cast<GlobalNamespace::BeatmapLevel*>(songcore_level_beatmap_level(level));
    }
    /// Always a FileSystemBeatmapLevelData, over the level's unpacked files.
    GlobalNamespace::FileSystemBeatmapLevelData* beatmap_level_data() const {
        return reinterpret_cast<GlobalNamespace::FileSystemBeatmapLevelData*>(songcore_level_beatmap_level_data(level));
    }

private:
    void release() {
        if (level) {
            songcore_level_release(level);
            level = nullptr;
        }
    }

    songcore_level const* level = nullptr;
};

/// A characteristic as registered. Owned, so it outlives the call that
/// reported it.
struct Characteristic {
    std::string serialized_name;
    std::string compound_id_part_name;
    std::string name_localization_key;
    std::string description_localization_key;
    std::int32_t sorting_order;
    bool requires_360_movement;
    bool contains_rotation_events;
    UnityEngine::Sprite* icon;
    GlobalNamespace::BeatmapCharacteristicSO* characteristic_so;
};

/// The mod keeping the play button disabled. Owned by the list that names it.
struct DisablingMod {
    std::string mod_id;
    std::string reason;
};

/// What was selected. Borrowed for the callback, except that `beatmap_key`
/// is the game's own, as it arrives.
struct LevelSelected {
    bool is_custom;
    bool is_wip;
    std::string_view level_id;
    /// Empty when the level has no hash.
    std::string_view hash;
    /// Null in the favourites and search views.
    GlobalNamespace::BeatmapLevelPack* level_pack;
    GlobalNamespace::BeatmapLevel* beatmap_level;
    GlobalNamespace::BeatmapKey const& beatmap_key;
    /// Null when the level is not custom.
    songcore_level const* custom_level;
    /// The characteristic's serialized name, when the level's Info.dat has
    /// details for the selected difficulty. Otherwise empty.
    std::string_view characteristic_name;
};

namespace detail {

inline songcore_str of(std::string_view text) { return {text.data(), text.size()}; }

inline std::optional<Level> held(songcore_level const* found) {
    if (!found) {
        return std::nullopt;
    }
    return Level(found);
}

/// Event callbacks, held here rather than as the ABI's user pointer, so a
/// trampoline already in flight runs the copy it took and one that starts
/// after an unsubscribe finds nothing. See `Subscription`.
template <typename Callback>
class Registry {
public:
    void add(void const* key, Callback callback) {
        std::lock_guard locked(mutex);
        callbacks.insert_or_assign(key, std::move(callback));
    }

    void remove(void const* key) {
        std::lock_guard locked(mutex);
        callbacks.erase(key);
    }

    template <typename... Args>
    void invoke(void const* key, Args&&... args) {
        Callback callback;
        {
            std::lock_guard locked(mutex);
            auto const found = callbacks.find(key);
            if (found == callbacks.end()) {
                return;
            }
            callback = found->second;
        }
        callback(std::forward<Args>(args)...);
    }

private:
    std::mutex mutex;
    std::unordered_map<void const*, Callback> callbacks;
};

/// One registry per event, so a trampoline knows where to look.
template <typename Callback>
inline void unsubscribe(Registry<Callback>& handlers, void const* key, uint64_t id, bool (*off)(uint64_t)) {
    off(id);
    handlers.remove(key);
    delete static_cast<char const*>(key);
}

} // namespace detail

// Capabilities

inline void register_capability(std::string_view capability) {
    songcore_register_capability(detail::of(capability));
}
inline void unregister_capability(std::string_view capability) {
    songcore_unregister_capability(detail::of(capability));
}
inline bool is_capability_registered(std::string_view capability) {
    return songcore_is_capability_registered(detail::of(capability));
}
inline std::vector<std::string> capabilities() {
    std::vector<std::string> found;
    songcore_capabilities(
        +[](void* user, songcore_str value) { static_cast<std::vector<std::string>*>(user)->emplace_back(text(value)); },
        &found);
    return found;
}

namespace detail {
using CapabilityChanged = std::function<void(std::string_view, songcore_event_kind)>;
inline Registry<CapabilityChanged>& capabilities_updated_handlers() {
    static Registry<CapabilityChanged> handlers;
    return handlers;
}
} // namespace detail

inline Subscription on_capabilities_updated(detail::CapabilityChanged callback) {
    auto const key = new char;
    auto& handlers = detail::capabilities_updated_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_capabilities_updated(
        +[](void* user, songcore_str capability, std::int32_t kind) {
            detail::capabilities_updated_handlers().invoke(user, text(capability),
                                                           static_cast<songcore_event_kind>(kind));
        },
        key);
    return Subscription(
        [key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_capabilities_updated); });
}

// Characteristics

namespace detail {

inline Characteristic copy(songcore_characteristic const& characteristic) {
    return Characteristic{
        .serialized_name = std::string(text(characteristic.serialized_name)),
        .compound_id_part_name = std::string(text(characteristic.compound_id_part_name)),
        .name_localization_key = std::string(text(characteristic.name_localization_key)),
        .description_localization_key = std::string(text(characteristic.description_localization_key)),
        .sorting_order = characteristic.sorting_order,
        .requires_360_movement = characteristic.requires_360_movement,
        .contains_rotation_events = characteristic.contains_rotation_events,
        .icon = reinterpret_cast<UnityEngine::Sprite*>(characteristic.icon),
        .characteristic_so =
            reinterpret_cast<GlobalNamespace::BeatmapCharacteristicSO*>(characteristic.characteristic_so),
    };
}

} // namespace detail

inline void register_characteristic(UnityEngine::Sprite* icon, std::string_view name_localization_key,
                                    std::string_view description_localization_key, std::string_view serialized_name,
                                    std::string_view compound_id_part_name, bool requires_360_movement,
                                    bool contains_rotation_events, std::int32_t sorting_order) {
    songcore_register_characteristic(
        reinterpret_cast<songcore_sprite*>(icon), detail::of(name_localization_key),
        detail::of(description_localization_key), detail::of(serialized_name), detail::of(compound_id_part_name),
        requires_360_movement, contains_rotation_events, sorting_order);
}
inline void unregister_characteristic(std::string_view serialized_name) {
    songcore_unregister_characteristic(detail::of(serialized_name));
}

inline std::optional<Characteristic> characteristic_by_serialized_name(std::string_view serialized_name) {
    std::optional<Characteristic> found;
    songcore_characteristic_by_serialized_name(
        detail::of(serialized_name),
        +[](void* user, songcore_characteristic const* characteristic) {
            *static_cast<std::optional<Characteristic>*>(user) = detail::copy(*characteristic);
        },
        &found);
    return found;
}
inline std::optional<Characteristic> characteristic_by_value(GlobalNamespace::BeatmapCharacteristic characteristic) {
    std::optional<Characteristic> found;
    songcore_characteristic_by_value(
        static_cast<std::int32_t>(characteristic),
        +[](void* user, songcore_characteristic const* characteristic) {
            *static_cast<std::optional<Characteristic>*>(user) = detail::copy(*characteristic);
        },
        &found);
    return found;
}
inline std::vector<Characteristic> characteristics() {
    std::vector<Characteristic> found;
    songcore_characteristics(
        +[](void* user, songcore_characteristic const* characteristic) {
            static_cast<std::vector<Characteristic>*>(user)->push_back(detail::copy(*characteristic));
        },
        &found);
    return found;
}

namespace detail {
using CharacteristicChanged = std::function<void(Characteristic, songcore_event_kind)>;
inline Registry<CharacteristicChanged>& characteristics_updated_handlers() {
    static Registry<CharacteristicChanged> handlers;
    return handlers;
}
} // namespace detail

inline Subscription on_characteristics_updated(detail::CharacteristicChanged callback) {
    auto const key = new char;
    auto& handlers = detail::characteristics_updated_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_characteristics_updated(
        +[](void* user, songcore_characteristic const* characteristic, std::int32_t kind) {
            detail::characteristics_updated_handlers().invoke(user, detail::copy(*characteristic),
                                                              static_cast<songcore_event_kind>(kind));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_characteristics_updated);
    });
}

// Levels and loading

inline Completion refresh_songs(bool full_refresh) { return Completion(songcore_refresh_songs(full_refresh)); }
inline void refresh_level_packs() { songcore_refresh_level_packs(); }
inline Completion delete_song(std::string_view path) {
    return Completion(songcore_delete_song(detail::of(path)));
}
inline Completion delete_level(Level const& level) { return Completion(songcore_delete_level(level.get())); }

inline bool are_songs_refreshing() { return songcore_are_songs_refreshing(); }
inline bool are_songs_loaded() { return songcore_are_songs_loaded(); }
inline float load_progress() { return songcore_load_progress(); }

/// Calls `visit` for every level, each borrowed, with the WIP ones last.
template <typename F>
void all_levels(F&& visit) {
    songcore_all_levels(
        +[](void* user, songcore_level const* const* levels, std::size_t count) {
            using Visit = std::remove_reference_t<F>;
            (*static_cast<Visit*>(user))(std::span(levels, count));
        },
        &visit);
}

inline std::optional<Level> level_by_path(std::string_view path) {
    return detail::held(songcore_level_by_path(detail::of(path)));
}
inline std::optional<Level> level_by_id(std::string_view id) {
    return detail::held(songcore_level_by_id(detail::of(id)));
}
inline std::optional<Level> level_by_hash(std::string_view hash) {
    return detail::held(songcore_level_by_hash(detail::of(hash)));
}

/// The first level `predicate` wants, each tested one borrowed at a time.
template <typename F>
std::optional<Level> level_by_function(F&& predicate) {
    return detail::held(songcore_level_by_function(
        +[](void* user, songcore_level const* level) -> bool {
            using Predicate = std::remove_reference_t<F>;
            return (*static_cast<Predicate*>(user))(*level);
        },
        &predicate));
}

inline std::string preferred_level_path() {
    std::string path;
    songcore_preferred_level_path(
        +[](void* user, songcore_str value) { static_cast<std::string*>(user)->assign(text(value)); }, &path);
    return path;
}
inline std::string preferred_wip_level_path() {
    std::string path;
    songcore_preferred_wip_level_path(
        +[](void* user, songcore_str value) { static_cast<std::string*>(user)->assign(text(value)); }, &path);
    return path;
}
inline std::vector<std::string> root_level_paths() {
    std::vector<std::string> paths;
    songcore_root_level_paths(
        +[](void* user, songcore_str value) { static_cast<std::vector<std::string>*>(user)->emplace_back(text(value)); },
        &paths);
    return paths;
}
inline std::vector<std::string> root_wip_level_paths() {
    std::vector<std::string> paths;
    songcore_root_wip_level_paths(
        +[](void* user, songcore_str value) { static_cast<std::vector<std::string>*>(user)->emplace_back(text(value)); },
        &paths);
    return paths;
}
inline void add_level_path(std::string_view path, bool wip) { songcore_add_level_path(detail::of(path), wip); }
inline void remove_level_path(std::string_view path, bool wip) { songcore_remove_level_path(detail::of(path), wip); }

/// Null before the loader starts.
inline GlobalNamespace::BeatmapLevelPack* custom_level_pack() {
    return reinterpret_cast<GlobalNamespace::BeatmapLevelPack*>(songcore_custom_level_pack());
}
inline GlobalNamespace::BeatmapLevelPack* custom_wip_level_pack() {
    return reinterpret_cast<GlobalNamespace::BeatmapLevelPack*>(songcore_custom_wip_level_pack());
}
inline GlobalNamespace::BeatmapLevelsRepository* custom_beatmap_levels_repository() {
    return reinterpret_cast<GlobalNamespace::BeatmapLevelsRepository*>(songcore_custom_beatmap_levels_repository());
}

namespace detail {

using SongLoaderEvent = std::function<void()>;
using SongsLoaded = std::function<void(std::span<songcore_level const* const>)>;
using SongDeleted = std::function<void(songcore_level const&)>;
using PacksRefreshed = std::function<void(GlobalNamespace::BeatmapLevelsRepository*)>;

inline Registry<SongLoaderEvent>& songs_will_refresh_handlers() {
    static Registry<SongLoaderEvent> handlers;
    return handlers;
}
inline Registry<SongsLoaded>& songs_loaded_handlers() {
    static Registry<SongsLoaded> handlers;
    return handlers;
}
inline Registry<SongDeleted>& song_will_be_deleted_handlers() {
    static Registry<SongDeleted> handlers;
    return handlers;
}
inline Registry<SongLoaderEvent>& song_deleted_handlers() {
    static Registry<SongLoaderEvent> handlers;
    return handlers;
}
inline Registry<PacksRefreshed>& packs_refresh_handlers() {
    static Registry<PacksRefreshed> handlers;
    return handlers;
}

} // namespace detail

/// The events, main thread unless the C header says otherwise. Keep the
/// Subscription alive for as long as you mean to hear the event; the last
/// copy of it ends the subscription.

inline Subscription on_songs_will_refresh(detail::SongLoaderEvent callback) {
    auto const key = new char;
    auto& handlers = detail::songs_will_refresh_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_songs_will_refresh(
        +[](void* user) { detail::songs_will_refresh_handlers().invoke(user); }, key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_songs_will_refresh);
    });
}

inline Subscription on_songs_loaded(detail::SongsLoaded callback) {
    auto const key = new char;
    auto& handlers = detail::songs_loaded_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_songs_loaded(
        +[](void* user, songcore_level const* const* levels, std::size_t count) {
            detail::songs_loaded_handlers().invoke(user, std::span(levels, count));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_songs_loaded);
    });
}

inline Subscription on_song_will_be_deleted(detail::SongDeleted callback) {
    auto const key = new char;
    auto& handlers = detail::song_will_be_deleted_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_song_will_be_deleted(
        +[](void* user, songcore_level const* level) {
            detail::song_will_be_deleted_handlers().invoke(user, *level);
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_song_will_be_deleted);
    });
}

inline Subscription on_song_deleted(detail::SongLoaderEvent callback) {
    auto const key = new char;
    auto& handlers = detail::song_deleted_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_song_deleted(
        +[](void* user) { detail::song_deleted_handlers().invoke(user); }, key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_song_deleted);
    });
}

inline Subscription on_custom_level_packs_will_refresh(detail::PacksRefreshed callback) {
    auto const key = new char;
    auto& handlers = detail::packs_refresh_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_custom_level_packs_will_refresh(
        +[](void* user, songcore_beatmap_levels_repository* repository) {
            detail::packs_refresh_handlers().invoke(
                user, reinterpret_cast<GlobalNamespace::BeatmapLevelsRepository*>(repository));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_custom_level_packs_will_refresh);
    });
}

inline Subscription on_custom_level_packs_refreshed(detail::PacksRefreshed callback) {
    auto const key = new char;
    auto& handlers = detail::packs_refresh_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_custom_level_packs_refreshed(
        +[](void* user, songcore_beatmap_levels_repository* repository) {
            detail::packs_refresh_handlers().invoke(
                user, reinterpret_cast<GlobalNamespace::BeatmapLevelsRepository*>(repository));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_custom_level_packs_refreshed);
    });
}

// Level select

namespace detail {
using LevelSelectedEvent = std::function<void(songcore::LevelSelected const&)>;
inline Registry<LevelSelectedEvent>& level_was_selected_handlers() {
    static Registry<LevelSelectedEvent> handlers;
    return handlers;
}
} // namespace detail

inline Subscription on_level_was_selected(detail::LevelSelectedEvent callback) {
    auto const key = new char;
    auto& handlers = detail::level_was_selected_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_level_was_selected(
        +[](void* user, songcore_level_selected const* selected) {
            detail::level_was_selected_handlers().invoke(
                user,
                songcore::LevelSelected{
                    .is_custom = selected->is_custom,
                    .is_wip = selected->is_wip,
                    .level_id = text(selected->level_id),
                    .hash = text(selected->hash),
                    .level_pack = reinterpret_cast<GlobalNamespace::BeatmapLevelPack*>(selected->level_pack),
                    .beatmap_level = reinterpret_cast<GlobalNamespace::BeatmapLevel*>(selected->beatmap_level),
                    .beatmap_key = *reinterpret_cast<GlobalNamespace::BeatmapKey const*>(&selected->beatmap_key),
                    .custom_level = selected->custom_level,
                    .characteristic_name = text(selected->characteristic_name),
                });
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_level_was_selected);
    });
}

// The play button

inline void disable_play_button(std::string_view mod_id, std::string_view reason) {
    songcore_disable_play_button(detail::of(mod_id), detail::of(reason));
}
inline void enable_play_button(std::string_view mod_id) { songcore_enable_play_button(detail::of(mod_id)); }
inline std::vector<DisablingMod> play_button_disabling_mods() {
    std::vector<DisablingMod> mods;
    songcore_play_button_disabling_mods(
        +[](void* user, songcore_disabling_mod const* disabling, std::size_t count) {
            auto& mods = *static_cast<std::vector<DisablingMod>*>(user);
            for (auto const& one : std::span(disabling, count)) {
                mods.push_back(DisablingMod{.mod_id = std::string(text(one.mod_id)), .reason = std::string(text(one.reason))});
            }
        },
        &mods);
    return mods;
}

namespace detail {
using DisablingModsChanged = std::function<void(std::vector<DisablingMod>)>;
inline Registry<DisablingModsChanged>& disabling_mods_changed_handlers() {
    static Registry<DisablingModsChanged> handlers;
    return handlers;
}
} // namespace detail

inline Subscription on_play_button_disabling_mods_changed(detail::DisablingModsChanged callback) {
    auto const key = new char;
    auto& handlers = detail::disabling_mods_changed_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_play_button_disabling_mods_changed(
        +[](void* user, songcore_disabling_mod const* disabling, std::size_t count) {
            std::vector<DisablingMod> mods;
            for (auto const& one : std::span(disabling, count)) {
                mods.push_back(DisablingMod{.mod_id = std::string(text(one.mod_id)), .reason = std::string(text(one.reason))});
            }
            detail::disabling_mods_changed_handlers().invoke(user, std::move(mods));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_play_button_disabling_mods_changed);
    });
}

} // namespace songcore
