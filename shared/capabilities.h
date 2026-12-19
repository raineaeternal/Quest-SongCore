#pragma once

#include "common.h"

#ifdef __cplusplus
extern "C" {
#endif

void songcore_register_capability(songcore_str capability);
void songcore_unregister_capability(songcore_str capability);
bool songcore_is_capability_registered(songcore_str capability);
void songcore_capabilities(songcore_visit_str visit, void* user);
// `kind` is a songcore_event_kind. Runs after the list changes.
uint64_t songcore_on_capabilities_updated(void (*callback)(void* user, songcore_str capability, int32_t kind), void* user);
bool songcore_off_capabilities_updated(uint64_t subscription);

#ifdef __cplusplus
}
#endif
