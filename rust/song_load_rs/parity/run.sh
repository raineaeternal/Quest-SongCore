#!/usr/bin/env bash
# Checks the Rust ports against the C++ in src/Utils on main.
#
#   run.sh          host build; needs g++ 13+ and OpenSSL
#   run.sh arm64    AArch64 build using the real SHA1_NEON; needs
#                   ANDROID_NDK_HOME, qemu-aarch64-static and the
#                   aarch64-linux-android Rust target
#
# SONGCORE_REFERENCE picks another ref than origin/main.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(cd ../.. && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

reference=$out/reference
mkdir "$reference"
git -C "$root" archive "${SONGCORE_REFERENCE:-origin/main}" src/Utils include/Utils | tar -x -C "$reference"

flags=(-std=c++23 -O2 -w -I parity/stubs -I parity)
sources=(OggVorbis WavRiff Hashing)

build=(cargo build --release -p song_load_rs --features parity)
if [[ ${1:-} == arm64 ]]; then
    triple=aarch64-linux-android
    "${build[@]}" --target $triple
    library=$root/target/$triple/release/libsong_load_rs.a
    cxx=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/${triple}30-clang++
    flags+=(-march=armv8-a+crypto)
    # Android's static libc bundles a Rust std of its own.
    libs=(-static -ldl -Wl,--allow-multiple-definition)
    sources+=(Sha1Neon)
    runner=(qemu-aarch64-static)
else
    cargo test --release -p song_load_rs
    "${build[@]}"
    library=$root/target/release/libsong_load_rs.a
    cxx=${CXX:-g++}
    flags+=(-I parity/host)
    libs=(-lcrypto -lpthread -ldl)
    runner=()
fi
flags+=(-I "$reference/include" -I "$root/cpp/include")

objects=()
for name in "${sources[@]}"; do
    "$cxx" "${flags[@]}" -c "$reference/src/Utils/$name.cpp" -o "$out/$name.o"
    objects+=("$out/$name.o")
done
"$cxx" "${flags[@]}" -DSongCore=SongCoreRust -c parity/rust_glue.cpp -o "$out/rust_glue.o"
objects+=("$out/rust_glue.o")

"$cxx" "${flags[@]}" parity/parity.cpp "${objects[@]}" "$library" "${libs[@]}" -o "$out/parity"
TMPDIR=$out "${runner[@]}" "$out/parity"
