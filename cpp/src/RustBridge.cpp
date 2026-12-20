// The C++ that Rust calls because it needs lapiz, BSML, or SongCore's own
// custom types, which cannot cross the FFI. Anything Rust can do or own
// itself, it does: see overrides.rs and the class check in hooks/level_packs.rs.

#include "songcore_bridge.h"

#include "LevelSelect.hpp"
#include "Overrides/OneSaberOverride.hpp"
#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/LevelLoader.hpp"
#include "SongLoader/NavigationControllerUpdater.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "SongLoader/SaveDataFactory.hpp"
#include "UI/ColorsOptions.hpp"
#include "UI/DeleteLevelButton.hpp"
#include "UI/IconCache.hpp"
#include "UI/PlayButtonsUpdater.hpp"
#include "UI/ProgressBar.hpp"
#include "UI/RefreshSongButton.hpp"
#include "UI/RequirementsListManager.hpp"
#include "Utils/Guard.hpp"
#include "hooking.hpp"
#include "logging.hpp"

#include "beatsaber-hook/api.hpp"
#include "custom-types/register.hpp"
#include "bsml/BSML.hpp"
#include "bsml/BSML-Lite/Creation/Image.hpp"
#include "bsml/BSML/MainThreadScheduler.hpp"
#include "lapiz/zenject/Zenjector.hpp"
#include "Zenject/DiContainer.hpp"
#include "Zenject/FromBinderNonGeneric.hpp"
#include "Zenject/ConcreteIdArgConditionCopyNonLazyBinder.hpp"
#include "Zenject/ScopeConcreteIdArgConditionCopyNonLazyBinder.hpp"
#include "UnityEngine/Sprite.hpp"

#include <cstring>
#include <ctime>
#include <string_view>
#include <thread>

using namespace SongCore::CustomJSONData;
using SongCore::SongLoader::CustomBeatmapLevel;

// The thread that ran `sc_install`, for `sc_is_main_thread`.
static std::thread::id mainThreadId;

extern "C" {
void* sc_custom_save_data_v3(void* data, Il2CppString* json) {
    return Guard("Reading custom level info v2", [&]() -> void* {
        return SaveDataFactory::Create(static_cast<GlobalNamespace::StandardLevelInfoSaveData*>(data), StringW(json));
    });
}

void* sc_custom_save_data_v4(void* data, Il2CppString* json) {
    return Guard("Reading custom level info v4", [&]() -> void* {
        return SaveDataFactory::Create(static_cast<BeatmapLevelSaveDataVersion4::BeatmapLevelSaveData*>(data), StringW(json));
    });
}

void* sc_new_level(sc_level_args const* args) {
    return Guard("Creating a level", [&]() -> void* {
        return CustomBeatmapLevel::New(
            args->folder,
            static_cast<CustomLevelInfoSaveDataV2*>(args->save_data_v2),
            static_cast<CustomBeatmapLevelSaveDataV4*>(args->save_data_v4),
            static_cast<GlobalNamespace::FileSystemBeatmapLevelData*>(args->level_data)->i___GlobalNamespace__IBeatmapLevelData(),
            false,
            args->id,
            args->song_name,
            args->song_sub_name,
            args->song_author,
            ArrayW<StringW>(args->mappers),
            ArrayW<StringW>(args->lighters),
            args->bpm,
            args->loudness,
            args->time_offset,
            args->preview_start,
            args->preview_duration,
            args->duration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            static_cast<GlobalNamespace::FileSystemPreviewMediaData*>(args->preview)->i___GlobalNamespace__IPreviewMediaData(),
            static_cast<System::Collections::Generic::Dictionary_2<
                System::ValueTuple_3<GlobalNamespace::GameplayType, GlobalNamespace::BeatmapCharacteristic, GlobalNamespace::BeatmapDifficulty>,
                GlobalNamespace::BeatmapBasicData*>*>(args->basic_data)
        );
    });
}

void* sc_custom_level_data(void* level) {
    return Guard("Reading a custom level's data", [&]() -> void* {
        auto custom = i2c::try_cast<CustomBeatmapLevel*>(static_cast<Il2CppObject*>(level));
        return custom ? custom->beatmapLevelData : nullptr;
    });
}

void sc_install() noexcept {
    i2c::functions::initialize();

    mainThreadId = std::this_thread::get_id();
    srand(time(nullptr));
    custom_types::Register::AutoRegister();
    BSML::Init();
    Hooks::InstallHooks();
}

void sc_zenject_install(int32_t location, void (*install)(void* context, Il2CppObject* container), void* context) {
    Lapiz::Zenject::Zenjector::Get()->Install(static_cast<Lapiz::Zenject::Location>(location), [install, context](Zenject::DiContainer* container) {
        install(context, reinterpret_cast<Il2CppObject*>(container));
    });
}

}

namespace {
template <typename Service>
void Bind(Zenject::DiContainer* container) {
    container->BindInterfacesAndSelfTo<Service*>()->AsSingle()->NonLazy();
}
}

extern "C" {
void sc_zenject_bind(Il2CppObject* container, int32_t service) {
    // The order is sc_service's, see rust/songcore/src/zenject.rs.
    using namespace SongCore;
    auto diContainer = reinterpret_cast<Zenject::DiContainer*>(container);
    switch (service) {
        case SC_SERVICE_LEVEL_LOADER: Bind<SongLoader::LevelLoader>(diContainer); break;
        case SC_SERVICE_RUNTIME_SONG_LOADER: Bind<SongLoader::RuntimeSongLoader>(diContainer); break;
        case SC_SERVICE_ICON_CACHE: Bind<UI::IconCache>(diContainer); break;
        case SC_SERVICE_NAVIGATION_CONTROLLER_UPDATER: Bind<SongLoader::NavigationControllerUpdater>(diContainer); break;
        case SC_SERVICE_PLAY_BUTTONS_UPDATER: Bind<UI::PlayButtonsUpdater>(diContainer); break;
        case SC_SERVICE_REQUIREMENTS_LIST_MANAGER: Bind<UI::RequirementsListManager>(diContainer); break;
        case SC_SERVICE_COLORS_OPTIONS: Bind<UI::ColorsOptions>(diContainer); break;
        case SC_SERVICE_PROGRESS_BAR: Bind<UI::ProgressBar>(diContainer); break;
        case SC_SERVICE_DELETE_LEVEL_BUTTON: Bind<UI::DeleteLevelButton>(diContainer); break;
        case SC_SERVICE_REFRESH_SONG_BUTTON: Bind<UI::RefreshSongButton>(diContainer); break;
        case SC_SERVICE_LEVEL_SELECT: Bind<LevelSelect>(diContainer); break;
        case SC_SERVICE_ROTATION_SPAWN_LINES_OVERRIDE: Bind<Overrides::RotationSpawnLinesOverride>(diContainer); break;
        case SC_SERVICE_ONE_SABER_OVERRIDE: Bind<Overrides::OneSaberOverride>(diContainer); break;
        default: WARNING("Unknown service to bind: {}", service); break;
    }
}

bool sc_is_main_thread() {
    return std::this_thread::get_id() == mainThreadId;
}

void sc_main_thread_schedule(void (*run)(void* context), void* context) {
    BSML::MainThreadScheduler::Schedule([run, context]() { run(context); });
}

void sc_main_thread_schedule_until(bool (*until)(void* context), void (*run)(void* context), void* context) {
    BSML::MainThreadScheduler::ScheduleUntil([until, context]() { return until(context); }, [run, context]() { run(context); });
}

Il2CppObject* sc_sprite_from_array(uint8_t const* data, size_t length) {
    ArrayW<uint8_t> array(length);
    if (length) std::memcpy(array.begin(), data, length);
    return reinterpret_cast<Il2CppObject*>(BSML::Lite::ArrayToSprite(array));
}

Il2CppObject* sc_icon_for_path(char const* path) {
    auto cache = SongCore::UI::IconCache::get_instance();
    if (!cache || !path) return nullptr;
    return cache->GetIconForPath(path);
}
}
