#ifdef SONGCORE_RUST
#include "songcore_bridge.h"

#include "SongLoader/CustomLevelPack.hpp"
#include "SongLoader/RuntimeSongLoader.hpp"
#include "logging.hpp"

#include "beatsaber-hook/find.hpp"
#include "bsml/BSML.hpp"
#include "bsml/BSML/MenuButtons/MenuButton.hpp"
#include "custom-types/register.hpp"
#include "flamingo/installer.hpp"

#include <list>
#include <string>
#include <vector>

extern bool NoteSpawnLinesOverrideLevelIsCustom;
extern bool NoteSpawnLinesOverrideShowLines;

// Offsets the Rust hooks read directly.
static_assert(offsetof(Il2CppString, length) == 16);
static_assert(offsetof(Il2CppString, chars) == 20);
static_assert(offsetof(Il2CppArraySize, vector) == 32);

namespace {
    struct DataField : custom_types::FieldRegistrator {
        std::string fieldName;
        Il2CppClass* klass;
        int32_t position;

        DataField(char const* name, Il2CppClass* klass, int32_t position) : fieldName(name), klass(klass), position(position) {}
        char const* name() const override { return fieldName.c_str(); }
        Il2CppType const* type() const override { return &klass->byval_arg; }
        size_t size() const override { return sizeof(void*); }
        uint16_t fieldAttributes() const override { return FIELD_ATTRIBUTE_PRIVATE; }
        int32_t offset() const override { return position; }
    };

    struct DataMethod : custom_types::MethodRegistrator {
        std::string methodName;
        sc_method_desc desc;
        std::vector<Il2CppType const*> parameters;

        explicit DataMethod(sc_method_desc const& source) : methodName(source.name), desc(source) {
            for (size_t i = 0; i < source.param_count; i++) parameters.push_back(&source.params[i]->byval_arg);
        }
        char const* name() const override { return methodName.c_str(); }
        char const* csharpName() const override { return methodName.c_str(); }
        // Same flag choices as the DECLARE_CTOR and DECLARE_*_METHOD macros.
        int flags() const override {
            int base = METHOD_ATTRIBUTE_PUBLIC | METHOD_ATTRIBUTE_HIDE_BY_SIG;
            if (desc.constructor) return base | METHOD_ATTRIBUTE_SPECIAL_NAME | METHOD_ATTRIBUTE_RT_SPECIAL_NAME;
            if (desc.overrides) return base | (desc.overrides->flags & ~METHOD_ATTRIBUTE_ABSTRACT);
            return base;
        }
        MethodInfo const* virtualMethod() const override { return desc.overrides; }
        Il2CppType const* returnType() const override { return &desc.returns->byval_arg; }
        std::vector<Il2CppType const*> params() const override { return parameters; }
        uint8_t params_size() const override { return parameters.size(); }
        Il2CppMethodPointer methodPointer() const override { return reinterpret_cast<Il2CppMethodPointer>(const_cast<void*>(desc.pointer)); }
        InvokerMethod invoker() const override { return desc.invoker; }
    };

    // What the DECLARE_CLASS_CODEGEN macros generate, filled from data.
    struct DataClass : custom_types::TypeRegistration {
        std::string namespaceName;
        std::string className;
        std::vector<Il2CppClass*> implemented;
        std::list<DataField> fieldStorage;
        std::list<DataMethod> methodStorage;
        mutable Il2CppClass* created = nullptr;
        mutable bool isInitialized = false;
        char* staticData = nullptr;

        explicit DataClass(sc_class_desc const& desc) : namespaceName(desc.namespaze), className(desc.name) {
            implemented.assign(desc.interfaces, desc.interfaces + desc.interface_count);
            for (size_t i = 0; i < desc.field_count; i++) {
                int32_t offset = sizeof(Il2CppObject) + i * sizeof(void*);
                fieldStorage.emplace_back(desc.field_names[i], desc.field_types[i], offset);
            }
            for (size_t i = 0; i < desc.method_count; i++) methodStorage.emplace_back(desc.methods[i]);
        }

        std::vector<custom_types::FieldRegistrator*> const getFields() const override {
            std::vector<custom_types::FieldRegistrator*> result;
            for (auto& field : fieldStorage) result.push_back(const_cast<DataField*>(&field));
            return result;
        }
        std::vector<custom_types::StaticFieldRegistrator*> const getStaticFields() const override { return {}; }
        std::vector<custom_types::MethodRegistrator*> const getMethods() const override {
            std::vector<custom_types::MethodRegistrator*> result;
            for (auto& method : methodStorage) result.push_back(const_cast<DataMethod*>(&method));
            return result;
        }
        char*& static_fields() override { return staticData; }
        size_t static_fields_size() const override { return 0; }
        char const* name() const override { return className.c_str(); }
        char const* namespaze() const override { return namespaceName.c_str(); }
        char const* dllName() const override { return namespaceName.c_str(); }
        Il2CppClass* baseType() const override { return sc_class("System", "Object"); }
        std::vector<Il2CppClass*> const interfaces() const override { return implemented; }
        Il2CppTypeEnum typeEnum() const override { return IL2CPP_TYPE_CLASS; }
        uint32_t typeFlags() const override { return 0; }
        Il2CppClass*& klass() const override { return created; }
        size_t size() const override { return sizeof(Il2CppObject) + fieldStorage.size() * sizeof(void*); }
        TypeRegistration* customBase() const override { return nullptr; }
        bool initialized() const override { return isInitialized; }
        void setInitialized() const override { isInitialized = true; }
    };
}

extern "C" {
void sc_log(int32_t level, char const* message, size_t length) {
    std::string_view text(message, length);
    if (level >= 2) ERROR("{}", text);
    else if (level == 1) WARNING("{}", text);
    else INFO("{}", text);
}

Il2CppClass* sc_class(char const* namespaze, char const* name) {
    return i2c::find_class({std::string_view(namespaze), std::string_view(name)});
}

MethodInfo const* sc_method(Il2CppClass* klass, char const* name, int32_t argc) {
    return klass ? i2c::functions::class_get_method_from_name(klass, name, argc) : nullptr;
}

MethodInfo const* sc_virtual_method(Il2CppObject* object, MethodInfo const* method) {
    return i2c::functions::object_get_virtual_method(object, method);
}

int32_t sc_field_offset(Il2CppObject* object, char const* name) {
    auto field = i2c::functions::class_get_field_from_name(object->klass, name);
    return field ? field->offset : -1;
}

bool sc_is_instance(Il2CppObject* object, Il2CppClass* klass) {
    return object && klass && i2c::functions::class_is_assignable_from(klass, object->klass);
}

bool sc_invoke(MethodInfo const* method, void* object, void** args, Il2CppObject** result) {
    Il2CppException* exception = nullptr;
    auto value = i2c::functions::runtime_invoke(method, object, args, &exception);
    if (exception) {
        ERROR("Rust call to {} threw {}", method->name, exception->klass->name);
        return false;
    }
    if (result) *result = value;
    return true;
}

Il2CppReflectionType* sc_system_type(Il2CppClass* klass) {
    return i2c::get_system_type(klass);
}

void sc_store_reference(Il2CppObject* object, void** field, Il2CppObject* value) {
    i2c::functions::gc_wbarrier_set_field(object, field, value);
}

bool sc_hook(char const* name, MethodInfo const* target, void* replacement, void** original, bool final_hook) {
    if (!target || !target->methodPointer) return false;
    flamingo::HookPriority priority{};
    priority.is_final = final_hook;
    auto result = flamingo::Install(flamingo::HookInfo{
        replacement,
        reinterpret_cast<void*>(target->methodPointer),
        original,
        flamingo::HookNameMetadata{.name = name},
        std::move(priority),
    });
    return result.has_value();
}

void* sc_register_class(sc_class_desc const* desc) {
    // Lives as long as the game, like the macro-generated registrations.
    auto registration = new DataClass(*desc);
    custom_types::Register::AddType(registration);
    return registration;
}

Il2CppClass* sc_registered_class(void* registration) {
    return static_cast<DataClass*>(registration)->created;
}

Il2CppClass* sc_custom_level_pack_class() {
    return i2c::class_of<SongCore::SongLoader::CustomLevelPack*>();
}

Il2CppClass* sc_runtime_song_loader_class() {
    return i2c::class_of<SongCore::SongLoader::RuntimeSongLoader*>();
}

void sc_note_spawn_lines(bool* level_is_custom, bool* show_lines) {
    *level_is_custom = NoteSpawnLinesOverrideLevelIsCustom;
    *show_lines = NoteSpawnLinesOverrideShowLines;
}

bool sc_songs_refreshing(Il2CppObject* loader) {
    return reinterpret_cast<SongCore::SongLoader::RuntimeSongLoader*>(loader)->get_AreSongsRefreshing();
}

void sc_refresh_songs(Il2CppObject* loader) {
    reinterpret_cast<SongCore::SongLoader::RuntimeSongLoader*>(loader)->RefreshSongs(false);
}

Il2CppObject* sc_menu_button_new(char const* text, char const* hover_hint, void (*on_click)(void*), void* context) {
    return reinterpret_cast<Il2CppObject*>(BSML::MenuButton::Make_new(text, hover_hint, [on_click, context]() { on_click(context); }));
}

void sc_menu_button_register(Il2CppObject* button, bool registered) {
    auto menuButton = reinterpret_cast<BSML::MenuButton*>(button);
    if (registered) BSML::Register::RegisterMenuButton(menuButton);
    else BSML::Register::UnRegisterMenuButton(menuButton);
}
}
#endif
