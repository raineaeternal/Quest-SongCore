# Rust in SongCore

## Layout

| Path | Contents |
| --- | --- |
| `cpp` | The C++ that Rust needs: mod entry points, the bridge and its headers. |
| `shared` | The public C++ API. Its path is part of the published package. |
| `rust/song_load_rs` | Hashing and audio length. No il2cpp, so it is tested on a PC. |
| `rust/songcore_il2cpp` | Bridge bindings and custom class descriptions. |
| `rust/songcore_ui` | UI bindings. No UI class is ported yet. |
| `rust/songcore` | Hooks, entry points, and the one static library that links the rest. |
| `rust/songcore.cmake` | Builds the Rust library and links it into the mod. |
| `cpp/src/RustBridge.cpp` | What has only a C++ interface: `custom-types` and BSML. |

## Reference

The original C++ mod is on `main`. It is the specification for the port. Read it there,
for example with `git show main:src/Utils/Hashing.cpp`.

## Game access

Hooks use [quest-hook-rs](https://github.com/QuestPackageManager/quest-hook-rs) and
`bs_cordl`. `#[hook]` checks the declared types against the game's method when it
installs. A mismatch logs `Failed to install Rust hook <name>` and leaves the method
alone, so check the log after a game update.

A hook types only what it reads, plus interface parameters. Forwarded classes, strings and
arrays are `Il2CppObject`, which the check accepts for them. quest-hook-rs cannot mark a
hook final; a hook that must be final calls `flamingo_rs` itself.

## `bs_cordl`

`rust/songcore/Cargo.toml` takes the bindings from
[bs-cordl-rust](https://github.com/QuestPackageManager/bs-cordl-rust). The tag there picks the
game version, and Cargo fetches it.

`#[hook]` uses quest-hook-rs's `flamingo` backend, so it chains with other mods' Flamingo
hooks on the same method. PC builds use `retour`. The note spawn lines hook calls
`flamingo_rs` itself, because it must be final.

- The crate's `quest_hook` dependency must use the same URL as `rust/songcore/Cargo.toml`,
  with no `rev` in either, so that Cargo builds one copy. It also needs
  `default-features = false` and `il2cpp_v39`.
- Each class a hook names needs its feature in `rust/songcore/Cargo.toml`.

## Custom types and BSML

`custom-types` builds classes from abstract registrators, so `RustBridge.cpp` implements
those once from data Rust passes in. A Rust class needs no C++ of its own. BSML stays a
C++ library with a small function in the bridge for each thing Rust needs from it.

The bridge supports classes deriving from `System.Object`, private reference fields, and
`void` methods. Value-type fields, return values, coroutines and destructors need adding
for the other UI classes.

Rules:

- Never keep an il2cpp object outside a managed field. The garbage collector cannot see
  Rust's heap.
- Store references with `sc_store_reference`, which applies the write barrier.
- Run `custom_types::Register::AutoRegister` after registering Rust classes. `main.cpp`
  does not call it, because there are none yet.
- The public API in `shared/` stays C++, because other mods link against it.

## Port status

The mod does not load songs yet, and it exports none of the API declared in `shared/`.

| Ported | Not ported |
| --- | --- |
| Level hashing, Ogg and WAV length | Level loading, song loader, cache, config |
| Telemetry, obstacle merging, cover release, legacy BPM events hooks | Download icon and all other hooks |
| Note spawn lines hook, which hides nothing until the save data is ported | The map's `showRotationNoteSpawnLines` setting |
| | UI, overrides, characteristics, capabilities, public API |

## Building and checking

The mod needs, besides the usual `qpm2` setup:

- the nightly toolchain in `rust/rust-toolchain.toml`,
- `qpm2` on `PATH`, or `QPM2_PATH` set to it, for the build scripts of `flamingo_rs` and
  quest-hook-rs,
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` if your git config rewrites GitHub URLs to SSH.

```sh
rust/song_load_rs/parity/run.sh          # host
rust/song_load_rs/parity/run.sh arm64    # real SHA1_NEON under qemu
```

The parity run reads `src/Utils` and `include/Utils` from `origin/main` into a temporary
directory, so this branch holds no copy of them. It compares that C++ with Rust bit for bit
on generated input. Set `SONGCORE_REFERENCE` to use another ref. Once `main` has this
branch merged, point it at the last commit that has the C++. CI runs the host version. It
does not cover anything that uses il2cpp.

Known differences from the C++ in hashing and audio:

- Where the C++ reads uninitialized memory (Ogg files under 4096 bytes, WAV files under
  44 bytes), Rust reads zeros.
- A zero WAV block size is undefined behaviour in C++. Rust copies what AArch64 does.
- If `is_regular_file` fails on an OS error such as denied permission, C++ throws.
  Rust treats the file as missing.
- Log messages are not all identical.

## Hash parity with PC

The level ID must match [PC SongCore](https://github.com/Kylemc1413/SongCore), so shared
playlists and leaderboards find the same map. The parity run includes a transcription of
PC's `Hashing.cs` (commit `6033363`) and requires PC, C++ and Rust to agree on every
generated level that has all its referenced files. It does not run the C# itself.

PC and Quest differ on incomplete V4 maps:

| Case | PC | Quest |
| --- | --- | --- |
| Audio data file missing | Hashes the rest | No hash |
| Beatmap missing, lightshow present | Hashes the lightshow | Skips the lightshow |

The C++ `BasicVerifyMap` rejects both before hashing, so Quest never produces a differing
ID. The level loader port must keep that check.

Windows also resolves filenames that Quest may not: different casing on a case-sensitive
filesystem, or `\` as a separator. `BasicVerifyMap` treats those files as missing.

## Differences from `dev/rust`

That branch predates the QPM2 migration, so this one starts from `main` and takes its
crate layout and Corrosion setup. Its hashing and audio code would have changed results:

- The hash was lowercase. C++ writes uppercase, and the hash is part of the level ID.
- `Info.dat` was tried before `info.dat`.
- A missing V4 audio file was skipped instead of failing the hash.
- An empty lightshow filename failed the hash.
- A difficulty with a missing beatmap still hashed its lightshow.
- Info.dat was parsed again with `serde`, separately from the game's parser.
- Audio length came from `symphonia`, which is a different algorithm from ours.

## Not verified

Nothing that touches il2cpp has been run on a headset with the `flamingo` backend or
since the C++ was removed.
