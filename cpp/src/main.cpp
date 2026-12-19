#include "SongCore.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "SongLoader/LevelLoader.hpp"
#include "UI/IconCache.hpp"
#include "UI/Register.hpp"
#include "Overrides/RotationSpawnLinesOverride.hpp"
#include "Overrides/OneSaberOverride.hpp"
#include "songcore_bridge.h"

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

#include "Capabilities.hpp"
#include "Characteristics.hpp"
#include "PlayButtonInteractable.hpp"

void RegisterDefaultCharacteristics();

// The C++ parts of startup. rust/songcore_qmod/src/startup.rs has the entry points and
// calls these. An exception here ends the game, as nothing would work after it.
extern "C" {
void sc_install() noexcept {
    i2c::functions::initialize();

    srand(time(nullptr));
    custom_types::Register::AutoRegister();
    BSML::Init();

    Hooks::InstallHooks();
}

void sc_install_ui() noexcept {
    auto z = Lapiz::Zenject::Zenjector::Get();

    z->Install(Lapiz::Zenject::Location::App, [](::Zenject::DiContainer* container){
        INFO("Installing RSL to location App from SongCore");
        container->BindInterfacesAndSelfTo<SongCore::Capabilities*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::Characteristics*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::PlayButtonInteractable*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::SongLoader::LevelLoader*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::SongLoader::RuntimeSongLoader*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::UI::IconCache*>()->AsSingle()->NonLazy();
    });

    SongCore::UI::RegisterUI();

    z->Install(Lapiz::Zenject::Location::GameCore, [](::Zenject::DiContainer* container) {
        container->BindInterfacesAndSelfTo<SongCore::Overrides::RotationSpawnLinesOverride*>()->AsSingle()->NonLazy();
        container->BindInterfacesAndSelfTo<SongCore::Overrides::OneSaberOverride*>()->AsSingle()->NonLazy();
    });

    RegisterDefaultCharacteristics();
}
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
