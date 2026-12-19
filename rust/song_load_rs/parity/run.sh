#!/usr/bin/env bash
# Checks the Rust ports against the C++ in cpp/src/Utils.
#
#   run.sh          host build; needs g++ 13+ and OpenSSL
#   run.sh arm64    AArch64 build using the real SHA1_NEON; needs
#                   ANDROID_NDK_HOME, qemu-aarch64-static and the
#                   aarch64-linux-android Rust target
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(cd ../.. && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

flags=(-std=c++23 -O2 -w -I parity/stubs -I parity)
sources=("$root/cpp/src/Utils/OggVorbis.cpp" "$root/cpp/src/Utils/WavRiff.cpp")

if [[ ${1:-} == arm64 ]]; then
    triple=aarch64-linux-android
    cargo build --release --target $triple
    library=target/$triple/release/libsong_load_rs.a
    cxx=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/${triple}30-clang++
    flags+=(-march=armv8-a+crypto)
    # Android's static libc bundles a Rust std of its own.
    libs=(-static -ldl -Wl,--allow-multiple-definition)
    sources+=("$root/cpp/src/Utils/Sha1Neon.cpp")
    runner=(qemu-aarch64-static)
else
    cargo test --release
    cargo build --release
    library=target/release/libsong_load_rs.a
    cxx=${CXX:-g++}
    flags+=(-I parity/host)
    libs=(-lcrypto -lpthread -ldl)
    runner=()
fi
flags+=(-I "$root/cpp/include")

# Each file Rust replaces is built twice: as written, and calling into Rust.
objects=()
for source in "${sources[@]}" "$root/cpp/src/Utils/Hashing.cpp"; do
    name=$(basename "$source" .cpp)
    "$cxx" "${flags[@]}" -c "$source" -o "$out/$name.o"
    objects+=("$out/$name.o")
    [[ $name == Sha1Neon ]] && continue
    "$cxx" "${flags[@]}" -DSongCore=SongCoreRust -DSONGCORE_RUST -c "$source" -o "$out/$name.rust.o"
    objects+=("$out/$name.rust.o")
done

"$cxx" "${flags[@]}" parity/parity.cpp "${objects[@]}" "$library" "${libs[@]}" -o "$out/parity"
TMPDIR=$out "${runner[@]}" "$out/parity"
