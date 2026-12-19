# Rust in SongCore

## Layout

| Path | Contents |
| --- | --- |
| `cpp` | The C++ mod: sources and private headers. |
| `shared` | The public C++ API. Its path is part of the published package. |
| `rust/song_load_rs` | Hashing and audio length. No il2cpp, so it is tested on a PC. |
| `rust/songcore_il2cpp` | Bridge bindings and custom class descriptions. |
| `rust/songcore_ui` | UI classes and their logic. |
| `rust/songcore` | Hooks, entry points, and the one static library that links the rest. |
| `rust/songcore.cmake` | Builds the Rust library and links it into the mod. |
| `cpp/src/RustBridge.cpp` | What has only a C++ interface: `custom-types`, BSML, SongCore's classes. |

## Game access

Hooks use [quest-hook-rs](https://github.com/QuestPackageManager/quest-hook-rs) and
`bs_cordl`. `#[hook]` checks the declared types against the game's method when it
installs. A mismatch logs `Failed to install Rust hook <name>` and leaves the method
alone, so check the log after a game update.

A hook types only what it reads, plus interface parameters. Forwarded classes, strings and
arrays are `Il2CppObject`, which the check accepts for them. The note spawn lines hook calls
`flamingo_rs` itself, because quest-hook-rs cannot mark a hook final.

The UI crate still reaches the game through the bridge.

## `bs_cordl`

`rust/songcore/Cargo.toml` takes the bindings from
[bs-cordl-rust](https://github.com/QuestPackageManager/bs-cordl-rust). The tag there picks the
game version, and Cargo fetches it.

`bs_cordl` turns on quest-hook-rs's `inline_hook` backend, and quest-hook-rs rejects
`inline_hook` together with `flamingo`. So `#[hook]` uses `inline_hook`, which does not
chain with other mods' Flamingo hooks on the same method.

- The crate's `quest_hook` dependency must use the same URL as `rust/songcore/Cargo.toml`,
  with no `rev` in either, so that Cargo builds one copy. It also needs
  `default-features = false` and `il2cpp_v39`.
- Each class a hook names needs its feature in `rust/songcore/Cargo.toml`.

## Custom types and BSML

`custom-types` builds classes from abstract registrators, so `RustBridge.cpp` implements
those once from data Rust passes in. A Rust class needs no C++ of its own. BSML stays a
C++ library with a small function in the bridge for each thing Rust needs from it.

The bridge supports what has been needed so far: classes deriving from `System.Object`,
private reference fields, and `void` methods. Value-type fields, return values,
coroutines and destructors need adding before the other UI classes can move.

Rules:

- Never keep an il2cpp object outside a managed field. The garbage collector cannot see
  Rust's heap.
- Store references with `sc_store_reference`, which applies the write barrier.
- Register Rust classes after the C++ ones they mention, then run `AutoRegister` again.
- The public API in `shared/` stays C++, because other mods link against it.

## Port status

| Ported | Not ported |
| --- | --- |
| Level hashing, Ogg and WAV length | Level loading, song loader, cache, config |
| Telemetry, obstacle merging, cover release, download icon, legacy BPM events, note spawn lines hooks | Other hooks |
| `RefreshSongButton` | Other UI classes, overrides, characteristics, capabilities |

## Building and checking

`-DSONGCORE_RUST=OFF` builds the original C++, which stays in the tree as the
specification.

The mod needs, besides the usual `qpm2` setup:

- the nightly toolchain in `rust/rust-toolchain.toml`,
- the legacy `qpm` on `PATH`, which `flamingo_rs`'s build script runs,
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` if your git config rewrites GitHub URLs to SSH.

```sh
rust/song_load_rs/parity/run.sh          # host
rust/song_load_rs/parity/run.sh arm64    # real SHA1_NEON under qemu
```

The parity run compiles the files in `cpp/src/Utils` twice, with and without Rust, and
compares results bit for bit on generated input. CI runs the host version. It does not
cover anything that uses il2cpp.

Known limits of "identical" for hashing and audio:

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

PC and Quest C++ differ on incomplete V4 maps:

| Case | PC | Quest C++ and Rust |
| --- | --- | --- |
| Audio data file missing | Hashes the rest | No hash |
| Beatmap missing, lightshow present | Hashes the lightshow | Skips the lightshow |

`BasicVerifyMap` rejects both before hashing, so Quest never produces a differing ID.
If that check is ever relaxed, change both implementations to follow PC.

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

Level loading, the metadata cache and parallel loading were not ported. Level loading
mostly builds il2cpp objects, so it gains the least.

## Not verified

Nothing that touches il2cpp has been run on a headset: the bridge, the hooks and
`RefreshSongButton` are only known to compile and link.
