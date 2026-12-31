#pragma once

#include "common.h"

// Default visibility, however the mod is compiled; see shared/common.h.
#pragma GCC visibility push(default)

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    SongCoreStr serialized_name;
    SongCoreStr compound_id_part_name;
    SongCoreStr name_localization_key;
    SongCoreStr description_localization_key;
    int32_t sorting_order;
    bool requires_360_movement;
    bool contains_rotation_events;
    songcore_sprite* icon;
    songcore_characteristic_so* characteristic_so;
} songcore_characteristic;

typedef void (*songcore_visit_characteristic)(void* user, songcore_characteristic const* characteristic);

// Creates the BeatmapCharacteristicSO and keeps it. Call at late_load at the
// latest, on the main thread.
void songcore_register_characteristic(songcore_sprite* icon, SongCoreStr name_localization_key,
                                      SongCoreStr description_localization_key, SongCoreStr serialized_name,
                                      SongCoreStr compound_id_part_name, bool requires_360_movement,
                                      bool contains_rotation_events, int32_t sorting_order);
void songcore_unregister_characteristic(SongCoreStr serialized_name);
// These find registered characteristics only, not the game's. They call
// `visit` and return true if one is found.
bool songcore_characteristic_by_serialized_name(SongCoreStr serialized_name, songcore_visit_characteristic visit,
                                                void* user);
bool songcore_characteristic_by_value(int32_t characteristic, songcore_visit_characteristic visit, void* user);
void songcore_characteristics(songcore_visit_characteristic visit, void* user);
// `kind` is a songcore_event_kind.
uint64_t songcore_on_characteristics_updated(
    void (*callback)(void* user, songcore_characteristic const* characteristic, int32_t kind), void* user);
bool songcore_off_characteristics_updated(uint64_t subscription);

#ifdef __cplusplus
}
#endif

#pragma GCC visibility pop
