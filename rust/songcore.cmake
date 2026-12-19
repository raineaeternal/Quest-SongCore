# il2cpp-free logic ported to Rust. OFF builds the original C++ instead.
option(SONGCORE_RUST "Use the Rust implementations in rust/song_load_rs" ON)
if(SONGCORE_RUST)
    include(FetchContent)
    set(Rust_CARGO_TARGET aarch64-linux-android)
    # quest-hook-rs needs nightly. Keep in step with rust/rust-toolchain.toml.
    set(Rust_TOOLCHAIN nightly-2026-08-13)
    find_program(LEGACY_QPM qpm)
    if(NOT LEGACY_QPM)
        message(FATAL_ERROR "flamingo_rs runs the legacy `qpm restore`; put qpm on PATH")
    endif()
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
    target_compile_definitions(${COMPILE_ID} PRIVATE SONGCORE_RUST)
    target_link_libraries(${COMPILE_ID} PRIVATE songcore_rust)
endif()
