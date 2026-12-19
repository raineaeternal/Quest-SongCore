include(FetchContent)
set(Rust_CARGO_TARGET aarch64-linux-android)
# quest-hook-rs needs nightly. Keep in step with rust/rust-toolchain.toml.
set(Rust_TOOLCHAIN nightly-2026-08-13)
FetchContent_Declare(Corrosion
    GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git
    GIT_TAG v0.6)
FetchContent_MakeAvailable(Corrosion)
corrosion_import_crate(MANIFEST_PATH rust/songcore/Cargo.toml CRATE_TYPES staticlib LOCKED)
# For bindgen in quest-hook-rs and flamingo_rs. flamingo_rs reads only the clang
# arguments, so without --sysroot there it picks up the host's headers.
corrosion_set_env_vars(songcore_rust
    "CFLAGS_aarch64_linux_android=--target=aarch64-linux-android${ANDROID_PLATFORM_LEVEL}"
    "ANDROID_NDK_HOME=${ANDROID_NDK}"
    "CARGO_NDK_SYSROOT_PATH=${ANDROID_TOOLCHAIN_ROOT}/sysroot"
    "BINDGEN_EXTRA_CLANG_ARGS=--target=aarch64-linux-android${ANDROID_PLATFORM_LEVEL} --sysroot=${ANDROID_TOOLCHAIN_ROOT}/sysroot")
target_link_libraries(${COMPILE_ID} PRIVATE songcore_rust)
# Export the loader entry points and the C ABI in shared/songcore.h, nothing
# else. The glob keeps the archive members that only other mods call.
target_link_options(${COMPILE_ID} PRIVATE
    "-Wl,--version-script=${CMAKE_CURRENT_SOURCE_DIR}/rust/exports.map"
    "-Wl,--undefined-glob=songcore_*")
set_property(TARGET ${COMPILE_ID} APPEND PROPERTY LINK_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/rust/exports.map")
