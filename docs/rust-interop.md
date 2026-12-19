# Rust in SongCore

## Layout

| Path | Contents |
| --- | --- |
| `Cargo.toml` | The workspace, the shared dependencies and the build profiles. |
| `cpp` | The C++ bridge and its headers. `rust/songcore/build.rs` compiles it into the mod. |
| `shared` | The public C ABI, one header per area. Its path is part of the published package. |
| `rust/song_load_rs` | Level files through `BeatmapSource`, hashing, audio length, the cache, finding levels, the refresh queue, config and `Info.dat` details. No il2cpp, so it is tested on a PC. |
| `rust/songcore_il2cpp` | Bridge bindings and custom class descriptions. |
| `rust/songcore_core` | Level loader, song loader, characteristics, capabilities, play button and level select. |
| `rust/songcore_ui` | The UI: buttons, modals, progress bar, icons and pack navigation. |
| `rust/songcore` | `libsongcore.so`: the entry points, hooks, Zenject services and the C ABI. |
| `scripts/strip.py` | Puts the stripped library in `build` and the unstripped one in `build/debug`. |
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

The workspace `Cargo.toml` takes the bindings from
[bs-cordl-rust](https://github.com/QuestPackageManager/bs-cordl-rust). The tag there picks the
game version, and Cargo fetches it.

`#[hook]` uses quest-hook-rs's `flamingo` backend, so it chains with other mods' Flamingo
hooks on the same method. PC builds use `retour`. The note spawn lines hook calls
`flamingo_rs` itself, because it must be final.

- Each crate takes `quest_hook` and `bs_cordl` from the workspace, so Cargo builds one
  copy. bs_cordl's own `quest_hook` uses the same URL with no `rev`.
- Each class a crate names needs its feature in that crate's `Cargo.toml`.

## Custom types and BSML

`custom-types` builds classes from abstract registrators, so `RustBridge.cpp` implements
those once from data Rust passes in. A Rust class needs no C++ of its own. BSML stays a
C++ library with a small function in the bridge for each thing Rust needs from it.

The bridge supports classes deriving from `System.Object`, reference fields, and methods
that take references, `int` or `bool` and return nothing, a `bool` or a reference. Add an
invoker in `rust/songcore_il2cpp/src/class.rs` for any other shape.

Rules:

- Never keep an il2cpp object outside a managed field. The garbage collector cannot see
  Rust's heap.
- Store references with `sc_store_reference`, which applies the write barrier.
- Rust classes register with `register_now` at `late_load`, after `sc_install` runs
  `custom_types::Register::AutoRegister` and `BSML::Init`.
- Do not hold a state lock across `bsml::parse`. BSML calls back into the host class.

## Services

`rust/songcore/src/services.rs` registers one Zenject class per location:
`SongCore.AppService`, `SongCore.MenuService` and `SongCore.GameCoreService`. Each runs
the parts of the C++ services it replaces in the C++ binding order, because Zenject
constructs, initializes and ticks in binding order.

## Public API

The headers in `shared/` are a C ABI. They replace the C++ `SongCore::API` headers, so mods
that used those headers must move to them. `rust/songcore/src/api.rs` implements them. Keep
the headers and that file the same.

| Header | Contents |
| --- | --- |
| `songcore.h` | Includes all the others. |
| `common.h` | `songcore_str`, `songcore_event_kind` and the string visitor. |
| `capabilities.h` | Capabilities. |
| `play_button.h` | Mods that disable the play button. |
| `characteristics.h` | Custom characteristics. |
| `levels.h` | `songcore_level` and `songcore_completion`. |
| `loading.h` | Refreshing, deleting, finding levels and level paths. |
| `level_select.h` | The level selected event. |

Each header includes what it needs, so a mod can include only the headers it uses.

- A `songcore_level` is a reference-counted loaded level. Callbacks borrow it. The
  `songcore_level_by_*` functions return a held level. Release it with
  `songcore_level_release`.
- Strings are UTF-8 `songcore_str` values with a length and no terminator.
- An event function returns a subscription handle. Give it to the matching `songcore_off_*`
  function to unsubscribe.
- The level details are the raw `Info.dat` text from `songcore_level_info`. The C++ API
  gave parsed save data instead.

## Port status

Everything on `main` is ported. Nothing that uses il2cpp has run on a headset yet.

## Building and checking

Cargo builds everything. `rust/songcore/build.rs` compiles the C++ with the `cc` crate,
using the include paths, flags and libraries in `toolchain.json`, which `qpm2 restore`
writes. `qpm2 s build` runs `cargo ndk` with the NDK from `qpm2.json`, then
`scripts/strip.py`. The build also writes `build/compile_commands.json` for clangd.

The final link goes through [wild](https://github.com/wild-linker/wild), a fast linker.
`.cargo/config.toml` asks for it by name on every Android link, and clang finds it through
`PATH`. The mod exports only what rustc exports for a cdylib: `setup`, `late_load` and the
`#[no_mangle]` functions of the C ABI. rustc writes that version script itself, so wild
needs no second one.

`qpm2 s build-debug` does the same with the `dev` profile, for faster rebuilds. It compiles
this repository's crates and `bs_cordl` with
[Cranelift](https://github.com/rust-lang/rustc_codegen_cranelift) and other dependencies
with LLVM. Its library replaces the one in `build`, so run `qpm2 s build` before
packaging. Cranelift does not list Android as supported: if a debug build misbehaves, build
with `CARGO_PROFILE_DEV_CODEGEN_BACKEND=llvm` to rule it out. All builds use rustc's
parallel front end, `-Zthreads=8` in `.cargo/config.toml`; lower it if memory runs out.

A change to any C++ file recompiles all of them, because `cc` is not incremental.

The mod needs, besides the usual `qpm2` setup:

- the nightly toolchain in `rust-toolchain.toml`, with its Cranelift component,
- [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), installed from git until the next
  release: `cargo install cargo-ndk --git https://github.com/bbqsrc/cargo-ndk --rev 8cffdefb`.
  The NDK r30 sysroot `#error`s on bindgen runs without a versioned `--target`, which
  released 4.1.2 does not pass,
- wild on `PATH`: `cargo binstall wild-linker`,
- `qpm2` on `PATH`, or `QPM2_PATH` set to it, for the build scripts of `flamingo_rs` and
  quest-hook-rs,
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` if your git config rewrites GitHub URLs to SSH.

```sh
cargo test -p song_load_rs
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

These differ from the C++ on purpose, as on `dev/rust-interop-fern`:

- If the config file is not valid JSON, or one setting has the wrong type, every setting is
  the default. The C++ kept the settings it could read. The file stays as it is until the
  next save.
- The cache accepts a whole-number `songDuration`. The C++ ignored it.
- A level folder with a file that cannot be read has no fingerprint, so it is not cached.
  The C++ skipped the file.

## Zipped levels

`BeatmapSource` reads a level from a folder or a zip, and hashing, lengths and file checks
go through it. Finding levels does not return zips while `FIND_ZIPS` in
`rust/song_load_rs/src/library.rs` is false, so no zip reaches the loader. Zips need a
headset test before that changes.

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

That branch predates the QPM2 migration, so this one starts from `main` and takes only its
crate layout. Its hashing and audio code would have changed results:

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
