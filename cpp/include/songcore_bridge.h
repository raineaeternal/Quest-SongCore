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

// Startup, from late_load: il2cpp's function table, custom-types and BSML.
void sc_install(void);

Il2CppClass* sc_class(char const* namespaze, char const* name);
MethodInfo const* sc_method(Il2CppClass* klass, char const* name, int32_t argc);
int32_t sc_field_offset(Il2CppObject* object, char const* name);
/// Reads a static reference field. Null if the class or field is missing.
Il2CppObject* sc_static_field_object(Il2CppClass* klass, char const* name);
bool sc_is_instance(Il2CppObject* object, Il2CppClass* klass);
bool sc_invoke(MethodInfo const* method, void* object, void** args, Il2CppObject** result);
Il2CppReflectionType* sc_system_type(Il2CppClass* klass);
void sc_store_reference(Il2CppObject* object, void** field, Il2CppObject* value);

void* sc_register_class(sc_class_desc const* desc);
Il2CppClass* sc_registered_class(void* registration);
// Registers at once, for classes whose field types are other custom types.
void* sc_register_class_now(sc_class_desc const* desc);
// `il2cpp_object_new`: no constructor runs.
Il2CppObject* sc_object_new(Il2CppClass* klass);

// Libraries that only have a C++ interface.
Il2CppObject* sc_menu_button_new(char const* text, char const* hover_hint, void (*on_click)(void*), void* context);
void sc_menu_button_register(Il2CppObject* button, bool registered);

// lapiz. `location` is a Lapiz::Zenject::Location.
void sc_zenject_install(int32_t location, void (*install)(void* context, Il2CppObject* container), void* context);
// `BindInterfacesAndSelfTo(type).AsSingle().NonLazy()`.
void sc_zenject_bind(Il2CppObject* container, Il2CppClass* klass);
// `Bind(type).FromInstance(instance).AsSingle()`.
void sc_zenject_bind_instance(Il2CppObject* container, Il2CppClass* klass, Il2CppObject* instance);
// Null when nothing is bound.
Il2CppObject* sc_zenject_try_resolve(Il2CppObject* container, Il2CppClass* klass);

// BSML.
void sc_main_thread_schedule(void (*run)(void*), void* context);
void sc_main_thread_schedule_until(bool (*until)(void*), void (*run)(void*), void* context);
bool sc_bsml_parse(char const* text, size_t length, Il2CppObject* parent, Il2CppObject* host);
Il2CppObject* sc_bsml_cell_new(void);
Il2CppObject* sc_sprite_load_raw(uint8_t const* data, size_t length);
Il2CppObject* sc_sprite_from_array(uint8_t const* data, size_t length);
// BSML::Lite::CreateText in italics.
Il2CppObject* sc_text_create(Il2CppObject* parent, char const* text, size_t length, float font_size, float x, float y);
void* sc_gradient_parse(char const* text, size_t length);
// `out` receives a UnityEngine.Color32.
void sc_gradient_sample(void* gradient, float time, uint8_t* out);
// `out` receives a UnityEngine.Color.
bool sc_parse_html_color(char const* text, size_t length, float* out);
// A null `run` clears the callback.
void sc_modal_set_on_hide(Il2CppObject* modal, void (*run)(void*), void* context);
void sc_button_icon_set(Il2CppObject* button_icon_image, Il2CppObject* sprite);

// custom-types. `run` receives pointers to the arguments, in order.
typedef enum {
    SC_DELEGATE_VOID = 0,
    SC_DELEGATE_OBJECT = 1,
    SC_DELEGATE_OBJECT_INT = 2,
    SC_DELEGATE_INT_FLOAT = 3,
} sc_delegate_shape;
Il2CppObject* sc_delegate_new(Il2CppClass* delegate_class, sc_delegate_shape shape, void (*run)(void* context, void** args), void* context);
}
