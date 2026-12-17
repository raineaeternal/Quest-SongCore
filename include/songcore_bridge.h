#pragma once

// The only C++ the Rust crates call into. Declared again in
// rust/songcore_il2cpp/src/ffi.rs; keep the two in sync.

#include <stddef.h>
#include <stdint.h>

#include "beatsaber-hook/api.hpp"

extern "C" {
// A custom method. `invoker` unpacks il2cpp arguments and calls `pointer`.
typedef struct {
    char const* name;
    void const* pointer;
    InvokerMethod invoker;
    Il2CppClass* returns;
    Il2CppClass* const* params;
    size_t param_count;
    MethodInfo const* overrides;
    bool constructor;
} sc_method_desc;

// A custom class deriving from System.Object with private reference fields.
typedef struct {
    char const* namespaze;
    char const* name;
    Il2CppClass* const* interfaces;
    size_t interface_count;
    char const* const* field_names;
    Il2CppClass* const* field_types;
    size_t field_count;
    sc_method_desc const* methods;
    size_t method_count;
} sc_class_desc;

void sc_log(int32_t level, char const* message, size_t length);

Il2CppClass* sc_class(char const* namespaze, char const* name);
MethodInfo const* sc_method(Il2CppClass* klass, char const* name, int32_t argc);
MethodInfo const* sc_virtual_method(Il2CppObject* object, MethodInfo const* method);
int32_t sc_field_offset(Il2CppObject* object, char const* name);
bool sc_is_instance(Il2CppObject* object, Il2CppClass* klass);
bool sc_invoke(MethodInfo const* method, void* object, void** args, Il2CppObject** result);
Il2CppReflectionType* sc_system_type(Il2CppClass* klass);
void sc_store_reference(Il2CppObject* object, void** field, Il2CppObject* value);

bool sc_hook(char const* name, MethodInfo const* target, void* replacement, void** original, bool final_hook);

void* sc_register_class(sc_class_desc const* desc);
Il2CppClass* sc_registered_class(void* registration);

// SongCore types and libraries that only have a C++ interface.
Il2CppClass* sc_custom_level_pack_class();
Il2CppClass* sc_runtime_song_loader_class();
void sc_note_spawn_lines(bool* level_is_custom, bool* show_lines);
bool sc_songs_refreshing(Il2CppObject* loader);
void sc_refresh_songs(Il2CppObject* loader);
Il2CppObject* sc_menu_button_new(char const* text, char const* hover_hint, void (*on_click)(void*), void* context);
void sc_menu_button_register(Il2CppObject* button, bool registered);
}
