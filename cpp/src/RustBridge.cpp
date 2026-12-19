#include "songcore_bridge.h"

#include "logging.hpp"

#include "beatsaber-hook/find.hpp"
#include "bsml/BSML.hpp"
#include "bsml/BSML-Lite/Creation/Image.hpp"
#include "bsml/BSML-Lite/Creation/Text.hpp"
#include "bsml/BSML/Components/ButtonIconImage.hpp"
#include "bsml/BSML/Components/CustomListTableData.hpp"
#include "bsml/BSML/Components/ModalView.hpp"
#include "bsml/BSML/Components/TextGradientUpdater.hpp"
#include "bsml/BSML/MainThreadScheduler.hpp"
#include "bsml/BSML/MenuButtons/MenuButton.hpp"
#include "bsml/Helpers/utilities.hpp"
#include "custom-types/delegate.hpp"
#include "custom-types/register.hpp"
#include "lapiz/zenject/Zenjector.hpp"
#include "System/Type.hpp"
#include "Zenject/ConcreteIdArgConditionCopyNonLazyBinder.hpp"
#include "Zenject/ConcreteIdBinderNonGeneric.hpp"
#include "Zenject/DiContainer.hpp"
#include "Zenject/FromBinderNonGeneric.hpp"
#include "Zenject/ScopeConcreteIdArgConditionCopyNonLazyBinder.hpp"
#include "UnityEngine/RectTransform.hpp"

#include <cstring>
#include <list>
#include <string>
#include <vector>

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

int32_t sc_field_offset(Il2CppObject* object, char const* name) {
    auto field = i2c::functions::class_get_field_from_name(object->klass, name);
    return field ? field->offset : -1;
}

Il2CppObject* sc_static_field_object(Il2CppClass* klass, char const* name) {
    if (!klass) return nullptr;
    i2c::functions::Class_Init(klass);
    auto field = i2c::functions::class_get_field_from_name(klass, name);
    if (!field) return nullptr;
    Il2CppObject* value = nullptr;
    i2c::functions::field_static_get_value(field, &value);
    return value;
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

void* sc_register_class(sc_class_desc const* desc) {
    // Lives as long as the game, like the macro-generated registrations.
    auto registration = new DataClass(*desc);
    custom_types::Register::AddType(registration);
    return registration;
}

void* sc_register_class_now(sc_class_desc const* desc) {
    auto registration = new DataClass(*desc);
    custom_types::Register::ExplicitRegister({registration});
    return registration;
}

Il2CppObject* sc_object_new(Il2CppClass* klass) {
    return klass ? i2c::functions::object_new(klass) : nullptr;
}

Il2CppObject* sc_bsml_cell_new() {
    return reinterpret_cast<Il2CppObject*>(BSML::CustomCellInfo::New_ctor());
}

Il2CppClass* sc_registered_class(void* registration) {
    return static_cast<DataClass*>(registration)->created;
}

Il2CppObject* sc_menu_button_new(char const* text, char const* hover_hint, void (*on_click)(void*), void* context) {
    return reinterpret_cast<Il2CppObject*>(BSML::MenuButton::Make_new(text, hover_hint, [on_click, context]() { on_click(context); }));
}

void sc_menu_button_register(Il2CppObject* button, bool registered) {
    auto menuButton = reinterpret_cast<BSML::MenuButton*>(button);
    if (registered) BSML::Register::RegisterMenuButton(menuButton);
    else BSML::Register::UnRegisterMenuButton(menuButton);
}

void sc_zenject_install(int32_t location, void (*install)(void*, Il2CppObject*), void* context) {
    Lapiz::Zenject::Zenjector::Get()->Install(static_cast<Lapiz::Zenject::Location>(location), [install, context](Zenject::DiContainer* container) {
        install(context, reinterpret_cast<Il2CppObject*>(container));
    });
}

static System::Type* system_type(Il2CppClass* klass) {
    return reinterpret_cast<System::Type*>(i2c::get_system_type(klass));
}

void sc_zenject_bind(Il2CppObject* container, Il2CppClass* klass) {
    auto diContainer = reinterpret_cast<Zenject::DiContainer*>(container);
    diContainer->BindInterfacesAndSelfTo(system_type(klass))->AsSingle()->NonLazy();
}

void sc_zenject_bind_instance(Il2CppObject* container, Il2CppClass* klass, Il2CppObject* instance) {
    auto diContainer = reinterpret_cast<Zenject::DiContainer*>(container);
    diContainer->Bind(ArrayW<System::Type*>({system_type(klass)}))->FromInstance(reinterpret_cast<System::Object*>(instance))->AsSingle();
}

Il2CppObject* sc_zenject_try_resolve(Il2CppObject* container, Il2CppClass* klass) {
    auto diContainer = reinterpret_cast<Zenject::DiContainer*>(container);
    return reinterpret_cast<Il2CppObject*>(diContainer->TryResolve(system_type(klass)));
}

void sc_main_thread_schedule(void (*run)(void*), void* context) {
    BSML::MainThreadScheduler::Schedule([run, context]() { run(context); });
}

void sc_main_thread_schedule_until(bool (*until)(void*), void (*run)(void*), void* context) {
    BSML::MainThreadScheduler::ScheduleUntil([until, context]() { return until(context); }, [run, context]() { run(context); });
}

bool sc_bsml_parse(char const* text, size_t length, Il2CppObject* parent, Il2CppObject* host) {
    auto parser = BSML::parse_and_construct(std::string_view(text, length), reinterpret_cast<UnityEngine::Transform*>(parent), reinterpret_cast<System::Object*>(host));
    return parser != nullptr;
}

static ArrayW<uint8_t> byte_array(uint8_t const* data, size_t length) {
    ArrayW<uint8_t> array(length);
    if (length) std::memcpy(array.begin(), data, length);
    return array;
}

Il2CppObject* sc_sprite_load_raw(uint8_t const* data, size_t length) {
    return reinterpret_cast<Il2CppObject*>(BSML::Utilities::LoadSpriteRaw(byte_array(data, length)));
}

Il2CppObject* sc_sprite_from_array(uint8_t const* data, size_t length) {
    return reinterpret_cast<Il2CppObject*>(BSML::Lite::ArrayToSprite(byte_array(data, length)));
}

Il2CppObject* sc_text_create(Il2CppObject* parent, char const* text, size_t length, float font_size, float x, float y) {
    auto transform = reinterpret_cast<UnityEngine::RectTransform*>(parent);
    return reinterpret_cast<Il2CppObject*>(BSML::Lite::CreateText(transform, StringW(std::string_view(text, length)), font_size, UnityEngine::Vector2(x, y)));
}

void* sc_gradient_parse(char const* text, size_t length) {
    return BSML::Gradient::Parse(std::string_view(text, length));
}

void sc_gradient_sample(void* gradient, float time, uint8_t* out) {
    auto color = static_cast<BSML::Gradient*>(gradient)->Sample(time);
    out[0] = color.r;
    out[1] = color.g;
    out[2] = color.b;
    out[3] = color.a;
}

bool sc_parse_html_color(char const* text, size_t length, float* out) {
    auto color = BSML::Utilities::ParseHTMLColorOpt(std::string_view(text, length));
    if (!color) return false;
    out[0] = color->r;
    out[1] = color->g;
    out[2] = color->b;
    out[3] = color->a;
    return true;
}

void sc_modal_set_on_hide(Il2CppObject* modal, void (*run)(void*), void* context) {
    auto view = reinterpret_cast<BSML::ModalView*>(modal);
    if (run) view->onHide = [run, context]() { run(context); };
    else view->onHide = nullptr;
}

void sc_button_icon_set(Il2CppObject* button_icon_image, Il2CppObject* sprite) {
    reinterpret_cast<BSML::ButtonIconImage*>(button_icon_image)->SetIcon(reinterpret_cast<UnityEngine::Sprite*>(sprite));
}

Il2CppObject* sc_delegate_new(Il2CppClass* delegate_class, sc_delegate_shape shape, void (*run)(void*, void**), void* context) {
    switch (shape) {
        case SC_DELEGATE_VOID:
            return reinterpret_cast<Il2CppObject*>(custom_types::MakeDelegate<Il2CppObject*>(delegate_class, std::function<void()>([run, context]() {
                run(context, nullptr);
            })));
        case SC_DELEGATE_OBJECT:
            return reinterpret_cast<Il2CppObject*>(custom_types::MakeDelegate<Il2CppObject*>(delegate_class, std::function<void(Il2CppObject*)>([run, context](Il2CppObject* a) {
                void* args[] = {&a};
                run(context, args);
            })));
        case SC_DELEGATE_OBJECT_INT:
            return reinterpret_cast<Il2CppObject*>(custom_types::MakeDelegate<Il2CppObject*>(delegate_class, std::function<void(Il2CppObject*, int32_t)>([run, context](Il2CppObject* a, int32_t b) {
                void* args[] = {&a, &b};
                run(context, args);
            })));
        case SC_DELEGATE_INT_FLOAT:
            return reinterpret_cast<Il2CppObject*>(custom_types::MakeDelegate<Il2CppObject*>(delegate_class, std::function<void(int32_t, float)>([run, context](int32_t a, float b) {
                void* args[] = {&a, &b};
                run(context, args);
            })));
    }
    return nullptr;
}
}
