// The C++ that Rust calls because it needs custom-types or BSML. Anything Rust
// can do or own itself, it does.

#include "songcore_bridge.h"

#include "SongLoader/CustomBeatmapLevel.hpp"
#include "SongLoader/CustomLevelPack.hpp"
#include "Utils/Guard.hpp"

#include "beatsaber-hook/api.hpp"
#include "beatsaber-hook/arrayw.hpp"
#include "custom-types/register.hpp"
#include "bsml/BSML.hpp"
#include "bsml/BSML-Lite/Creation/Image.hpp"
#include "bsml/Helpers/utilities.hpp"

#include <cstring>
#include <ctime>

static ArrayW<uint8_t> ToArray(uint8_t const* data, size_t length) {
    ArrayW<uint8_t> array(length);
    if (length) std::memcpy(array.begin(), data, length);
    return array;
}

extern "C" {
void sc_install() noexcept {
    i2c::functions::initialize();

    srand(time(nullptr));
    custom_types::Register::AutoRegister();
    BSML::Init();
}

SongCore::SongLoader::CustomBeatmapLevel* sc_new_level(sc_level_args const* args) {
    return Guard("Creating a level", [&] {
        return SongCore::SongLoader::CustomBeatmapLevel::New(
            args->folder,
            /* hasPrecalculatedData */ false,
            args->id,
            args->song_name,
            args->song_sub_name,
            args->song_author,
            args->mappers,
            args->lighters,
            args->bpm,
            args->loudness,
            args->time_offset,
            args->preview_start,
            args->preview_duration,
            args->duration,
            GlobalNamespace::PlayerSensitivityFlag::Safe,
            args->preview->i___GlobalNamespace__IPreviewMediaData(),
            args->basic_data
        );
    });
}

GlobalNamespace::BeatmapLevelPack* sc_new_level_pack(StringW id, StringW name, UnityEngine::Sprite* cover) {
    return Guard("Creating a level pack", [&]() -> GlobalNamespace::BeatmapLevelPack* {
        return SongCore::SongLoader::CustomLevelPack::New_ctor(id, name, cover);
    });
}

UnityEngine::Sprite* sc_sprite_from_array(uint8_t const* data, size_t length) {
    return Guard("Decoding an image", [&]() -> UnityEngine::Sprite* { return BSML::Lite::ArrayToSprite(ToArray(data, length)); });
}

UnityEngine::Sprite* sc_icon_from_array(uint8_t const* data, size_t length) {
    return Guard("Decoding an icon", [&]() -> UnityEngine::Sprite* { return BSML::Utilities::LoadSpriteRaw(ToArray(data, length)); });
}
}
