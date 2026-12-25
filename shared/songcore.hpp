#pragma once

// C++ bindings over SongCore's C ABI. Text crosses as SongCoreStr, which is
// a std::string_view in C++ either way; std::string appears when the query
// copies it out. The game's types appear only where the value is one, like
// BeatmapKey. Levels given to a callback are borrowed for it, as the C
// headers say.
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
#include <memory>
#include <mutex>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

#include "GlobalNamespace/BeatmapCharacteristicSO.hpp"
#include "GlobalNamespace/BeatmapKey.hpp"
#include "GlobalNamespace/BeatmapLevel.hpp"
#include "GlobalNamespace/BeatmapLevelPack.hpp"
#include "GlobalNamespace/FileSystemBeatmapLevelData.hpp"
#include "UnityEngine/Sprite.hpp"

#include "songcore.h"

// The bindings' types and functions, visible however the mod is compiled;
// see shared/common.h.
#pragma GCC visibility push(default)

namespace songcore {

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
    std::string_view path() const { return songcore_level_path(level); }
    std::string_view id() const { return songcore_level_id(level); }
    /// Empty when the level has no hash.
    std::string_view hash() const { return songcore_level_hash(level); }
    /// The text of the level's Info.dat.
    std::string_view info() const { return songcore_level_info(level); }
    bool is_wip() const { return songcore_level_is_wip(level); }
    /// 2 for a V2 or V3 Info.dat, 4 for V4.
    std::int32_t info_version() const { return songcore_level_info_version(level); }

    GlobalNamespace::BeatmapLevel* beatmap_level() const {
        return reinterpret_cast<GlobalNamespace::BeatmapLevel*>(songcore_level_beatmap_level(level));
    }
    /// Always a FileSystemBeatmapLevelData, over the level's unpacked files. Null if it cannot be made.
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

inline void register_capability(std::string_view capability) { songcore_register_capability(capability); }
inline void unregister_capability(std::string_view capability) { songcore_unregister_capability(capability); }
inline bool is_capability_registered(std::string_view capability) {
    return songcore_is_capability_registered(capability);
}
inline std::vector<std::string> capabilities() {
    std::vector<std::string> found;
    songcore_capabilities(
        +[](void* user, SongCoreStr value) { static_cast<std::vector<std::string>*>(user)->emplace_back(value); },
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
        +[](void* user, SongCoreStr capability, std::int32_t kind) {
            detail::capabilities_updated_handlers().invoke(user, capability,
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
        .serialized_name = std::string(characteristic.serialized_name),
        .compound_id_part_name = std::string(characteristic.compound_id_part_name),
        .name_localization_key = std::string(characteristic.name_localization_key),
        .description_localization_key = std::string(characteristic.description_localization_key),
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
    songcore_register_characteristic(reinterpret_cast<songcore_sprite*>(icon), name_localization_key,
                                     description_localization_key, serialized_name, compound_id_part_name,
                                     requires_360_movement, contains_rotation_events, sorting_order);
}
inline void unregister_characteristic(std::string_view serialized_name) {
    songcore_unregister_characteristic(serialized_name);
}

inline std::optional<Characteristic> characteristic_by_serialized_name(std::string_view serialized_name) {
    std::optional<Characteristic> found;
    songcore_characteristic_by_serialized_name(
        serialized_name,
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

/// A held library: every level at one moment. For several questions, ask the same one.
class Library {
public:
    explicit Library(songcore_library const* borrowed) : library(songcore_library_retain(borrowed)) {}

    /// Nothing until the first refresh of the game is done.
    static std::optional<Library> current() {
        auto const held = songcore_library_current();
        if (!held) {
            return std::nullopt;
        }
        std::optional<Library> library(std::in_place, held);
        songcore_library_release(held);
        return library;
    }

    Library(Library const& other) : library(songcore_library_retain(other.library)) {}
    Library(Library&& other) noexcept : library(std::exchange(other.library, nullptr)) {}
    Library& operator=(Library other) noexcept {
        std::swap(library, other.library);
        return *this;
    }
    ~Library() { songcore_library_release(library); }

    /// The ABI's library, for the C functions.
    songcore_library const* get() const { return library; }

    /// Those that are not WIP first.
    std::vector<Level> levels() const {
        std::vector<Level> all;
        songcore_library_levels(
            library,
            +[](void* user, songcore_level const* const* levels, std::size_t count) {
                auto& all = *static_cast<std::vector<Level>*>(user);
                all.reserve(count);
                for (auto const level : std::span(levels, count)) {
                    all.emplace_back(level);
                }
            },
            &all);
        return all;
    }

    std::optional<Level> by_id(std::string_view id) const { return detail::held(songcore_library_by_id(library, id)); }
    std::optional<Level> by_hash(std::string_view hash) const {
        return detail::held(songcore_library_by_hash(library, hash));
    }
    std::optional<Level> by_path(std::string_view path) const {
        return detail::held(songcore_library_by_path(library, path));
    }

private:
    songcore_library const* library = nullptr;
};

/// What a refresh changed. Borrowed for the callback.
struct LibraryChange {
    songcore_library const* library;
    /// New, or loaded again.
    std::span<songcore_level const* const> added;
    /// Gone, or replaced by one in `added`.
    std::span<songcore_level const* const> removed;
};

/// Runs once, see songcore_done.
using Done = std::function<void(songcore_result)>;

namespace detail {
/// Frees the callback after its only run.
inline void run_done(void* user, songcore_result result) {
    std::unique_ptr<Done> const done(static_cast<Done*>(user));
    if (*done) {
        (*done)(result);
    }
}
} // namespace detail

inline void refresh(songcore_scope scope = SONGCORE_SCOPE_NEW, Done done = {}) {
    songcore_refresh(scope, detail::run_done, new Done(std::move(done)));
}
inline void refresh_folders(std::span<std::string const> paths, Done done = {}) {
    std::vector<SongCoreStr> const texts(paths.begin(), paths.end());
    songcore_refresh_folders(texts.data(), texts.size(), detail::run_done, new Done(std::move(done)));
}
inline void delete_level(Level const& level, Done done = {}) {
    songcore_delete_level(level.get(), detail::run_done, new Done(std::move(done)));
}

inline bool are_songs_refreshing() { return songcore_are_songs_refreshing(); }
inline float load_progress() { return songcore_load_progress(); }

inline void add_level_pack(GlobalNamespace::BeatmapLevelPack* pack) {
    songcore_add_level_pack(reinterpret_cast<songcore_beatmap_level_pack*>(pack));
}
inline void remove_level_pack(GlobalNamespace::BeatmapLevelPack* pack) {
    songcore_remove_level_pack(reinterpret_cast<songcore_beatmap_level_pack*>(pack));
}

inline std::string preferred_level_path() {
    std::string path;
    songcore_preferred_level_path(
        +[](void* user, SongCoreStr value) { static_cast<std::string*>(user)->assign(value); }, &path);
    return path;
}
inline std::string preferred_wip_level_path() {
    std::string path;
    songcore_preferred_wip_level_path(
        +[](void* user, SongCoreStr value) { static_cast<std::string*>(user)->assign(value); }, &path);
    return path;
}
inline std::vector<std::string> root_level_paths() {
    std::vector<std::string> paths;
    songcore_root_level_paths(
        +[](void* user, SongCoreStr value) { static_cast<std::vector<std::string>*>(user)->emplace_back(value); },
        &paths);
    return paths;
}
inline std::vector<std::string> root_wip_level_paths() {
    std::vector<std::string> paths;
    songcore_root_wip_level_paths(
        +[](void* user, SongCoreStr value) { static_cast<std::vector<std::string>*>(user)->emplace_back(value); },
        &paths);
    return paths;
}
inline void add_level_path(std::string_view path, bool wip) { songcore_add_level_path(path, wip); }
inline void remove_level_path(std::string_view path, bool wip) { songcore_remove_level_path(path, wip); }

namespace detail {

using RefreshStarted = std::function<void()>;
using RefreshEnded = std::function<void(songcore_result)>;
using LibraryChanged = std::function<void(LibraryChange const&)>;
using LevelWillBeDeleted = std::function<void(songcore_level const&)>;

inline Registry<RefreshStarted>& refresh_started_handlers() {
    static Registry<RefreshStarted> handlers;
    return handlers;
}
inline Registry<RefreshEnded>& refresh_ended_handlers() {
    static Registry<RefreshEnded> handlers;
    return handlers;
}
inline Registry<LibraryChanged>& library_changed_handlers() {
    static Registry<LibraryChanged> handlers;
    return handlers;
}
inline Registry<LevelWillBeDeleted>& level_will_be_deleted_handlers() {
    static Registry<LevelWillBeDeleted> handlers;
    return handlers;
}

} // namespace detail

/// The events, on the main thread. Keep the Subscription for as long as you want the
/// event; destroying it ends the subscription. See the C header for when they run.
// TODO: Decide whether to guarantee the main thread, see songs/events.rs.

inline Subscription on_refresh_started(detail::RefreshStarted callback) {
    auto const key = new char;
    auto& handlers = detail::refresh_started_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_refresh_started(
        +[](void* user) { detail::refresh_started_handlers().invoke(user); },
        key);
    return Subscription([key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_refresh_started); });
}

inline Subscription on_refresh_ended(detail::RefreshEnded callback) {
    auto const key = new char;
    auto& handlers = detail::refresh_ended_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_refresh_ended(
        +[](void* user, songcore_result result) { detail::refresh_ended_handlers().invoke(user, result); },
        key);
    return Subscription([key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_refresh_ended); });
}

inline Subscription on_library_changed(detail::LibraryChanged callback) {
    auto const key = new char;
    auto& handlers = detail::library_changed_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_library_changed(
        +[](void* user, songcore_library_change const* change) { detail::library_changed_handlers().invoke(user, LibraryChange{
                .library = change->library,
                .added = {change->added, change->added_count},
                .removed = {change->removed, change->removed_count},
            }); },
        key);
    return Subscription([key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_library_changed); });
}

inline Subscription on_level_will_be_deleted(detail::LevelWillBeDeleted callback) {
    auto const key = new char;
    auto& handlers = detail::level_will_be_deleted_handlers();
    handlers.add(key, std::move(callback));
    auto const id = songcore_on_level_will_be_deleted(
        +[](void* user, songcore_level const* level) { detail::level_will_be_deleted_handlers().invoke(user, *level); },
        key);
    return Subscription([key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_level_will_be_deleted); });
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
                    .level_id = selected->level_id,
                    .hash = selected->hash,
                    .level_pack = reinterpret_cast<GlobalNamespace::BeatmapLevelPack*>(selected->level_pack),
                    .beatmap_level = reinterpret_cast<GlobalNamespace::BeatmapLevel*>(selected->beatmap_level),
                    .beatmap_key = *reinterpret_cast<GlobalNamespace::BeatmapKey const*>(&selected->beatmap_key),
                    .custom_level = selected->custom_level,
                    .characteristic_name = selected->characteristic_name,
                });
        },
        key);
    return Subscription(
        [key, id, &handlers] { detail::unsubscribe(handlers, key, id, songcore_off_level_was_selected); });
}

// The play button

inline void disable_play_button(std::string_view mod_id, std::string_view reason) {
    songcore_disable_play_button(mod_id, reason);
}
inline void enable_play_button(std::string_view mod_id) { songcore_enable_play_button(mod_id); }
inline std::vector<DisablingMod> play_button_disabling_mods() {
    std::vector<DisablingMod> mods;
    songcore_play_button_disabling_mods(
        +[](void* user, songcore_disabling_mod const* disabling, std::size_t count) {
            auto& mods = *static_cast<std::vector<DisablingMod>*>(user);
            for (auto const& one : std::span(disabling, count)) {
                mods.push_back(DisablingMod{.mod_id = std::string(one.mod_id), .reason = std::string(one.reason)});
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
                mods.push_back(DisablingMod{.mod_id = std::string(one.mod_id), .reason = std::string(one.reason)});
            }
            detail::disabling_mods_changed_handlers().invoke(user, std::move(mods));
        },
        key);
    return Subscription([key, id, &handlers] {
        detail::unsubscribe(handlers, key, id, songcore_off_play_button_disabling_mods_changed);
    });
}

} // namespace songcore

#pragma GCC visibility pop
