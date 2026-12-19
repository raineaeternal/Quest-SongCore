#include "_config.h"
#include "logging.hpp"

#include "beatsaber-hook/api.hpp"
#include "scotland2/loader.hpp"

extern "C" void songcore_rs_install_hooks();

static modloader::ModInfo modInfo = {MOD_ID, VERSION, 0};

// Called at the early stages of game loading
SONGCORE_EXPORT_FUNC void setup(CModInfo* info) {
    *info = modInfo.to_c();
    INFO("Completed setup!");
}

// Called later on in the game loading - a good time to install function hooks
SONGCORE_EXPORT_FUNC void late_load() {
    i2c::functions::initialize();
    songcore_rs_install_hooks();
    INFO("SongCore loaded and initialized.");
}
