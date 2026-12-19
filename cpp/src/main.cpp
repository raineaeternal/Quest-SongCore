#include "SongCore.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "SongLoader/LevelLoader.hpp"
#include "SongLoader/NavigationControllerUpdater.hpp"
#include "UI/PlayButtonsUpdater.hpp"
#include "UI/IconCache.hpp"
#ifndef SONGCORE_RUST
#include "UI/RefreshSongButton.hpp"
#endif
#include "UI/RequirementsListManager.hpp"
#include "UI/ColorsOptions.hpp"
#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "Overrides/OneSaberOverride.hpp"
#include "UI/DeleteLevelButton.hpp"
#include "Utils/Cache.hpp"

#include "UI/ProgressBar.hpp"
#include "_config.h"
#include "config.hpp"
#include "lapiz/zenject/Zenjector.hpp"
#include "bsml/BSML.hpp"
#include "beatsaber-hook/safeptr.hpp"
#include "custom-types/register.hpp"
#include "logging.hpp"
#include "hooking.hpp"
#include "assets.hpp"
#include "Zenject/FromBinderNonGeneric.hpp"
#include "Zenject/ConcreteBinderGeneric_1.hpp"
#include "lapiz/utilities/ZenjectExtensions.hpp"
#include "lapiz/AttributeRegistration.hpp"

#include "LevelSelect.hpp"
#include "Capabilities.hpp"
#include "Characteristics.hpp"
#include "PlayButtonInteractable.hpp"
#include "UI/ProgressBar.hpp"
#include "config.hpp"
#include <filesystem>
#include <fstream>

void RegisterDefaultCharacteristics();
void EnsureNoMedia();
void SongLoaderInstalled();

#ifdef SONGCORE_RUST
extern "C" void songcore_rs_register_types();
extern "C" void songcore_rs_install_hooks();
extern "C" Il2CppReflectionType* songcore_rs_refresh_song_button_type();
#endif

static modloader::ModInfo modInfo = {MOD_ID, VERSION, 0};

// Called at the early stages of game loading
SONGCORE_EXPORT_FUNC void setup(CModInfo* info) {
    *info = modInfo.to_c();
    LoadConfig();
    INFO("Completed setup!");
}

// Called later on in the game loading - a good time to install function hooks
SONGCORE_EXPORT_FUNC void late_load() {
    i2c::functions::initialize();

    srand(time(nullptr));
    custom_types::Register::AutoRegister();
#ifdef SONGCORE_RUST
    // A second pass: Rust classes refer to the C++ ones by Il2CppClass, which
    // only exists once those are registered.
    songcore_rs_register_types();
    custom_types::Register::AutoRegister();
#endif
    BSML::Init();
    if (!LoadConfig()) SaveConfig();

    Hooks::InstallHooks();
#ifdef SONGCORE_RUST
    songcore_rs_install_hooks();
#endif
    auto z = Lapiz::Zenject::Zenjector::Get();

    // load cached hashes n stuff
    if (!SongCore::Utils::LoadSongInfoCache()) SongCore::Utils::SaveSongInfoCache();

    EnsureNoMedia();

    auto preferredCustomLevelPath = SongCore::API::Loading::GetPreferredCustomLevelPath();
    auto preferredCustomWIPLevelPath = SongCore::API::Loading::GetPreferredCustomWIPLevelPath();
    if (!preferredCustomLevelPath.empty() && !std::filesystem::exists(preferredCustomLevelPath)) std::filesystem::create_directories(preferredCustomLevelPath);
    if (!preferredCustomWIPLevelPath.empty() && !std::filesystem::exists(preferredCustomWIPLevelPath)) std::filesystem::create_directory(preferredCustomWIPLevelPath);

    z->Install(Lapiz::Zenject::Location::App, [](::Zenject::DiContainer* container){
        INFO("Installing RSL to location App from SongCore");
        container->BindInterfacesAndSelfTo<SongCore::Capabilities*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::Characteristics*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::PlayButtonInteractable*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::SongLoader::LevelLoader*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::SongLoader::RuntimeSongLoader*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::IconCache*>()->AsSingle()->NonLazy();
    });

    z->Install(Lapiz::Zenject::Location::Menu, [](::Zenject::DiContainer* container) {
        container->BindInterfacesAndSelfTo<SongCore::SongLoader::NavigationControllerUpdater*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::PlayButtonsUpdater*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::RequirementsListManager*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::ColorsOptions*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::ProgressBar*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::DeleteLevelButton*>()->AsSingle()->NonLazy();
#ifdef SONGCORE_RUST
        container->BindInterfacesAndSelfTo(reinterpret_cast<System::Type*>(songcore_rs_refresh_song_button_type()))->AsSingle()->NonLazy();
#else
        container->BindInterfacesAndSelfTo<SongCore::UI::RefreshSongButton*>()->AsSingle()->NonLazy();
#endif
        container->BindInterfacesAndSelfTo<SongCore::LevelSelect*>()->AsSingle()->NonLazy();
    });

    z->Install(Lapiz::Zenject::Location::GameCore, [](::Zenject::DiContainer* container) {
        container->BindInterfacesAndSelfTo<SongCore::Overrides::RotationSpawnLinesOverride*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::Overrides::OneSaberOverride*>()->AsSingle()->NonLazy();
    });


    RegisterDefaultCharacteristics();

    INFO("SongCore loaded and initialized.");
}

void RegisterDefaultCharacteristics() {
    SongCore::API::Characteristics::CharacteristicInfo missingCharacteristic(
        BSML::Lite::ArrayToSprite(ArrayW<uint8_t>(IncludedAssets::Resources::MissingChar_png)),
        "Missing Characteristic",
        "Missing Characteristic",
        "MissingCharacteristic",
        "MissingCharacteristic",
        false,
        false,
        1000
    );

    SongCore::API::Characteristics::CharacteristicInfo lightshow(
        BSML::Lite::ArrayToSprite(ArrayW<uint8_t>(IncludedAssets::Resources::Lightshow_png)),
        "Lightshow",
        "Lightshow",
        "Lightshow",
        "Lightshow",
        false,
        false,
        100
    );

    SongCore::API::Characteristics::CharacteristicInfo lawless(
        BSML::Lite::ArrayToSprite(ArrayW<uint8_t>(IncludedAssets::Resources::Lawless_png)),
        "Lawless",
        "Lawless - Anything Goes",
        "Lawless",
        "Lawless",
        false,
        false,
        101
    );

    SongCore::API::Characteristics::RegisterCustomCharacteristic(missingCharacteristic);
    SongCore::API::Characteristics::RegisterCustomCharacteristic(lightshow);
    SongCore::API::Characteristics::RegisterCustomCharacteristic(lawless);
}

void EnsureNoMedia() {
    // make sure songcore folder contains a .nomedia file to prevent icons and images absolutely decimating the images apps
    auto noMediaFilePath = std::filesystem::path("/sdcard/ModData/com.beatgames.beatsaber/Mods/SongCore/.nomedia");
    if (!std::filesystem::exists(noMediaFilePath)) {
        std::filesystem::create_directories(noMediaFilePath.parent_path());
        std::ofstream file(noMediaFilePath);
        file << '\0';
    }
}
