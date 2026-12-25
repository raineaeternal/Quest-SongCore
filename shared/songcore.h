#pragma once

// SongCore's public C ABI. Each header covers one area and can be included
// alone. Keep them in sync with rust/songcore_ui/src/api.rs.

#include "common.h"
#include "capabilities.h"
#include "play_button.h"
#include "characteristics.h"
#include "levels.h"
#include "loading.h"
#include "level_select.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#pragma GCC visibility pop
