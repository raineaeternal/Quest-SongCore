#pragma once

// Types shared by SongCore's C ABI. Keep in sync with rust/songcore/src/api.rs.
//
// Strings are UTF-8 and not null-terminated. A songcore_str passed in is read
// during the call. A songcore_str passed out is valid until the call or the
// callback returns, except the strings of a held songcore_level, which are
// valid while the level is held.
//
// il2cpp objects are passed as void*: an Il2CppObject*, or the named type.
//
// Events return a subscription handle, never 0. They can run on any thread
// unless stated otherwise.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    char const* data;
    size_t len;
} songcore_str;

typedef enum {
    SONGCORE_REGISTERED = 0,
    SONGCORE_UNREGISTERED = 1,
} songcore_event_kind;

typedef void (*songcore_visit_str)(void* user, songcore_str value);

#ifdef __cplusplus
}
#endif
