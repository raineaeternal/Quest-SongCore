#pragma once

#include "common.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

void songcore_register_capability(SongCoreStr capability);
void songcore_unregister_capability(SongCoreStr capability);
bool songcore_is_capability_registered(SongCoreStr capability);
void songcore_capabilities(songcore_visit_str visit, void* user);
// `kind` is a songcore_event_kind. Runs after the list changes.
uint64_t songcore_on_capabilities_updated(void (*callback)(void* user, SongCoreStr capability, int32_t kind), void* user);
bool songcore_off_capabilities_updated(uint64_t subscription);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
