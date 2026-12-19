# Rust in SongCore

## Layout

| Path | Contents |
| --- | --- |
| `cpp` | The C++ mod: sources and private headers. |
| `shared` | The public C++ API. Its path is part of the published package. |
| `rust/song_load_rs` | Beatmap sources, hashing, audio length, level files, finding and looking up levels, colors and the song info cache. No il2cpp or UI, so it is tested on a PC. |
| `rust/songcore_qmod` | The mod, `libsongcore.so`: startup, the song list, level loading, hooks, il2cpp and the C ABI. |
| `rust/songcore_qmod/build.rs` | Compiles `cpp` and links it into the mod. |
| `cpp/src/RustBridge.cpp` | The C++ functions Rust calls, kept few: those whose types are SongCore custom types that cannot cross the FFI. |
| `cpp/src/Compat.cpp` | The C++ API over state that Rust owns. |

## Beatmap sources

Hashing, lengths, the cache and file checks read a beatmap through the `BeatmapSource` enum in
`rust/song_load_rs/src/beatmap.rs`. They do not know where its files are.

| Variant | Contents |
| --- | --- |
| `Directory` | A level folder. |
| `Zip` | A zipped level, with Info.dat at the top of the archive. |

To add one, such as HTTP or SFTP, add a variant, and make `unpack` download it. Its fingerprint
must change whenever the files do, because it decides whether a cached hash is still valid.

`SongCache` is where hashes and lengths are kept: `MemCache` in memory, and `FileCache` also in
`CachedSongData.json`. `get_metadata` and `update_metadata` check the fingerprint for any of them.
`FileCache` drops beatmaps whose path no longer exists on disk, which would include URLs.

The game opens songs, covers and maps by path, so `Loader::load` unpacks zips to
`SongCore/Unpacked` in the temporary folder, which is emptied at startup. Only the
game reads those copies. Hashing and the cache still use the zip. A zipped
level's `customLevelPath` is its folder there, while the library stores and deletes it by
the zip's path. `find_levels` ignores zips inside a level's folder, which map editors leave there.

The temporary folder is the `temporaryFolder` setting, by default the game's cache folder,
`/data/data/com.beatgames.beatsaber/cache`.

TODO: write C++ custom types for `IBeatmapLevelData` and `IPreviewMediaData` that read from a
`BeatmapSource`, and stop unpacking.

The Info.dat version is separate from the source. The game's parser reads the file, and `Names`
in `loader.rs` turns V2, V3 and V4 save data into the same `LevelFiles`.

## Startup

The modloader calls `setup` and `late_load` in `rust/songcore_qmod/src/startup.rs`. They call
`sc_install` and `sc_install_ui` in `cpp/src/main.cpp` for what needs a C++ library: custom types,
C++ hooks, Zenject, BSML and the default characteristics.

## Logging

Rust uses the `log` macros. `logging.rs` sends them to paper2 through `paper2_log`, with the same
`SongCore` tag as the macros in `cpp/include/logging.hpp`, and logs panics. `setup` calls it first,
because earlier messages are lost. `song_load_rs` does not log.

## Song list

`rust/songcore_qmod/src/songs.rs` finds, loads, deletes and looks up levels. Its `Library`, from
`song_load_rs`, is the only list that counts. It holds each level in a `SafePtr`, because the
garbage collector does not see Rust's heap. `RefreshQueue` runs one refresh at a time and merges
those requested meanwhile.

`RuntimeSongLoader` stays a C++ custom type, because Zenject creates it and mods use it. It has the
level packs and the events, and Rust calls it at each step through the `sc_song*` functions. Its
inline getters are compiled into other mods, so the order and types of its fields must not change.

## Config

`rust/songcore_qmod/src/config.rs` owns `ModData/com.beatgames.beatsaber/Configs/SongCore.json` and
the defaults. Missing settings are added to the file when it loads, and unknown ones are dropped.
C++ has no copy. It reads and changes settings through the `songcore_rs_setting_*` and
`songcore_rs_level_path*` functions in `songcore_rs.h`.

## Game access

Hooks use [quest-hook-rs](https://github.com/QuestPackageManager/quest-hook-rs) and
`bs_cordl`. `#[hook]` checks the declared types against the game's method when it
installs. A mismatch logs `Failed to install Rust hook <name>` and leaves the method
alone, so check the log after a game update.

Hooks type every parameter and result with its `bs_cordl` type, forwarded ones included, so the
check compares the whole signature against the game's. SongCore's own classes are the exception:
they are not in `bs_cordl`, so Rust looks those classes up by name. The note spawn lines hook
calls `flamingo_rs` itself, because quest-hook-rs cannot mark a hook final.

## `bs_cordl`

`rust/songcore_qmod/Cargo.toml` takes the bindings from
[bs-cordl-rust](https://github.com/QuestPackageManager/bs-cordl-rust). The tag there picks the
game version, and Cargo fetches it.

`#[hook]` uses quest-hook-rs's `flamingo` backend, so it chains with other mods' Flamingo
hooks on the same method. PC builds use `retour`.

- The crate's `quest_hook` dependency must use the same URL as `rust/songcore_qmod/Cargo.toml`,
  with no `rev` in either, so that Cargo builds one copy. It also needs
  `default-features = false` and `il2cpp_v39`.
- Each class a hook names needs its feature in `rust/songcore_qmod/Cargo.toml`.

- `bs_cordl` maps C# enums to Rust enums, and an unlisted value in one is undefined
  behaviour. Never let Rust hold one that mods extend, such as `BeatmapCharacteristic` or
  `NoteLineLayer`. `loader.rs` shows the way around it: its dictionary keys hold plain `i32`s
  and name the game's tuple as their C# class. The characteristic and `ClampPatches` hooks are
  still C++, and need the same treatment.

## Custom types and UI

C++ owns what Rust cannot do itself. Custom types are declared in C++ with the
`custom-types` macros, and the single `AutoRegister` call in `main.cpp` registers them all.
`SongCore::UI::RegisterUI` binds all the menu UI. Rust describes no classes.

The public API in `shared/` also stays C++, because other mods link against it.

## C++ API over Rust

Where Rust owns the state, the C++ API only forwards to it, and Rust code uses the Rust version:

| C++ | Rust |
| --- | --- |
| `API::Capabilities` | `api::capabilities` |
| `API::PlayButton` | `api::play_button` |
| `API::Loading`: refreshing, deleting and getting levels | `songs` |
| `API::Loading`: level paths | `config` |
| What the level forces on gameplay (`Overrides::OneSaberOverride` and `RotationSpawnLinesOverride`) | `overrides` |

The two overrides keep their C++ Zenject bindings, because C++ has to read the custom save data,
but those bindings hold nothing: as the scene is set up they push what the level's save data says
to Rust through `songcore_rs_one_saber_override` and `songcore_rs_note_spawn_lines`, and the Rust
hooks read Rust's own copy.

`cpp/src/Compat.cpp` holds these shims. `API::Loading` is in `SongCore.cpp` and `RuntimeSongLoader.cpp`.
The API returns spans of `std::string` and runs C++ events,
so the file also keeps copies of the lists. Rust updates them through `sc_capability_changed` and
`sc_play_button_changed`, whichever side made the change. Move further parts of `API` the same way.
Copy an implementation into C++ only if its types cannot cross, as in the next section.

Only the C++ symbols that the headers in `shared` declare are exported. A new namespace or custom type there has to be added to the lists
in `build.rs`. `setup`, `late_load` and the `songcore_rs_*` functions are visible too, because rustc exports every
`no_mangle` function, but the `songcore_rs_*` ones are internal and may change.

## Deprecated C++

`RuntimeSongLoader` loads levels through Rust. The C++ functions of `LevelLoader` that take a
`std::filesystem::path` are a frozen copy marked `[[deprecated]]`, kept for mods built against
them. Do not change them. When they go, so does the part of `songcore_rs.h` marked for them.

These hand out C++ copies of what Rust owns. Changing a copy does nothing.

| Deprecated | Instead |
| --- | --- |
| `RuntimeSongLoader::CustomLevels` | `API::Loading::GetCustomLevels()` |
| `RuntimeSongLoader::CustomWIPLevels` | `API::Loading::GetCustomWIPLevels()` |
| `RuntimeSongLoader::AllLevels`, `API::Loading::GetAllLevels()` | `API::Loading::GetLevels()` |
| `API::Loading::GetRootCustomLevelPaths()`, `GetRootCustomWIPLevelPaths()` | `API::Loading::GetLevelPaths(wip)` |
| `SongLoader::SongDict` | A `std::vector` from the functions above, or `API::Loading::GetLevelByPath` |

APIs Rust mods cannot call because of their C++ types have versions taking only il2cpp types,
registered with il2cpp:

| il2cpp method | Instead of |
| --- | --- |
| `LevelLoader.LoadCustomBeatmapLevel(path, wip)`, optionally with save data | The deprecated overloads |
| `LevelLoader.GetSaveDataFromV3(path)`, `GetSaveDataFromV4(path)` | The deprecated overloads |
| `Characteristics.CreateCharacteristic(...)`, static, also registers it | `API::Characteristics::CreateCharacteristic` |

The deprecated `Deserialize` functions have none: they fill C++ structs of `std::` types.

Between our own C++ and Rust, pass text as `char const*`. Pass an `Il2CppString` only if the
other side needs one.

`SaveDataFactory` stays C++, because the custom save data types hold rapidjson values.

Never keep an il2cpp object outside a managed field or a `SafePtr`. The garbage collector cannot
see Rust's heap.

## Port status

| Ported | Not ported |
| --- | --- |
| Level hashing, Ogg and WAV length, song info cache, finding, reading and checking level files, creating the level objects, song list and refreshing, startup, config, capabilities, play button | The contents of the level packs |
| The telemetry, obstacle merging, cover release, download icon, legacy BPM events, note spawn lines, negative NJS (both halves), one saber, custom levels tab, entitlement, file URL, level lookup and cache, song list cell, filter pack, search keeping, leaderboard message, environment name, and beatmap version hooks | The gameplay audio hooks, the two repository hooks, the characteristic, custom label and override color hooks, and the play button re-apply. Each says its blocker in a `TODO:` above the hook. |

Custom types, UI and the public API stay in C++ for good.

## Building and checking

Cargo builds everything. `build.rs` compiles the C++ with the `cc` crate, using the include paths,
flags and libraries in `toolchain.json`, which `qpm2 restore` writes. The final link goes through
[wild](https://github.com/wild-linker/wild), a fast linker; install it with
`cargo binstall wild-linker`. `qpm2 s build` runs `cargo ndk`
with the NDK from `qpm2.json`, then `scripts/strip.py`, which puts the stripped library in `build`
and the unstripped one in `build/debug`. The build also writes `build/compile_commands.json` for clangd.

`qpm2 s build-debug` does the same with the `dev` profile, for faster rebuilds. It compiles this
repository's crates and `bs_cordl` with
[Cranelift](https://github.com/rust-lang/rustc_codegen_cranelift) and other dependencies with LLVM. The library is slower and replaces the one in `build`, so run `qpm2 s build`
before packaging. Cranelift does not list Android as supported: if a debug build misbehaves, build
with `CARGO_PROFILE_DEV_CODEGEN_BACKEND=llvm` to rule it out. All builds use rustc's parallel front
end, `-Zthreads=8` in `.cargo/config.toml`; lower it if memory runs out.

A change to any C++ file recompiles all of them, because `cc` is not incremental.

Ported C++ is deleted; git history has the originals.

The mod needs, besides the usual `qpm2` setup:

- the nightly toolchain in `rust-toolchain.toml`, with its Cranelift component,
- [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), installed from git until the next release:
  `cargo install --git https://github.com/bbqsrc/cargo-ndk`. The NDK r30 sysroot `#error`s on
  bindgen runs without a versioned `--target`, which released 4.1.2 does not pass,
- [wild](https://github.com/wild-linker/wild), `cargo binstall wild-linker`, plus one
  `ln -s "$PWD/scripts/wild-merged" ~/.cargo/bin/` per checkout: `.cargo/config.toml`
  asks for it by name on every Android link, and clang finds it through `PATH`.
  The wrapper merges rustc's version script with build.rs's C++ API map, which
  wild does not do itself,
- `qpm2` on `PATH`, or `QPM2_PATH` set to it, for the build scripts of `flamingo_rs` and
  quest-hook-rs,
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` if your git config rewrites GitHub URLs to SSH.

```sh
cargo test -p song_load_rs
```

CI runs these tests. They cover that crate, and nothing that uses il2cpp.

Before the C++ hashing and audio code was deleted, a generated-input comparison found no
difference from Rust. Known exceptions:

- Where the C++ read uninitialized memory (Ogg files under 4096 bytes, WAV files under
  44 bytes), Rust reads zeros.
- A zero WAV block size was undefined behaviour in C++. Rust copies what AArch64 does.
- If `is_regular_file` failed on an OS error such as denied permission, C++ threw.
  Rust treats the file as missing.
- Log messages are not all identical.

The level loader was not part of that comparison. It differs from the C++ copy on purpose:

- A level the C++ threw on, such as one with a bad environment index, is logged and skipped.
- `#RGBA` colors get the alpha they spell. BSML's parser divides the single digit by 255.

## Hash parity with PC

The level ID must match [PC SongCore](https://github.com/Kylemc1413/SongCore), so shared
playlists and leaderboards find the same map. The deleted
comparison also matched a transcription of PC's `Hashing.cs` (commit `6033363`) on every
generated level that had all its referenced files. It did not run the C# itself.

PC and Quest differ on incomplete V4 maps:

| Case | PC | Quest |
| --- | --- | --- |
| Audio data file missing | Hashes the rest | No hash |
| Beatmap missing, lightshow present | Hashes the lightshow | Skips the lightshow |

`LevelFiles::missing_file` rejects both before hashing, so Quest never produces a differing ID.
If that check is ever relaxed, change the Rust to follow PC.

Windows also resolves filenames that Quest may not: different casing on a case-sensitive
filesystem, or `\` as a separator. `LevelFiles::missing_file` treats those files as missing.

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

Parallel loading was not ported.

## Not verified

Nothing that touches il2cpp has been run on a headset: the bridge, the
level loader and the hooks were only known to compile and link with the former CMake build. The
Cargo build and the shims in `Compat.cpp` have not been built yet.
