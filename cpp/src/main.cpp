#include "_config.h"
#include "logging.hpp"

#include "beatsaber-hook/api.hpp"
#include "beatsaber-hook/utils.hpp"
#include "bsml/BSML.hpp"
#include "custom-types/register.hpp"
#include "scotland2/loader.hpp"

#include <cstdlib>
#include <ctime>

extern "C" void songcore_rs_setup(char const* configPath);
extern "C" void songcore_rs_late_load();

static modloader::ModInfo modInfo = {MOD_ID, VERSION, 0};

// Called at the early stages of game loading
SONGCORE_EXPORT_FUNC void setup(CModInfo* info) {
    *info = modInfo.to_c();
    songcore_rs_setup(get_config_path(MOD_ID).c_str());
    INFO("Completed setup!");
}

// Called later on in the game loading - a good time to install function hooks
SONGCORE_EXPORT_FUNC void late_load() {
    i2c::functions::initialize();

    srand(time(nullptr));
    custom_types::Register::AutoRegister();
    BSML::Init();

    songcore_rs_late_load();
}
