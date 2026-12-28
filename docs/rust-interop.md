# Rust in SongCore

## Layout

| Path | Contents |
| --- | --- |
| `cpp` | The C++ that stays C++: the `custom-types` classes, their UI, the bridge and its headers. |
| `shared` | The public C ABI, one header per area, and `songcore.hpp`, its C++ bindings in UTF-8 strings and the game's own types. Its path is part of the published package. |
| `rust/sha1_neon` | `SHA1_NEON` from `main`: the same interface, output and NEON rounds, with a portable fallback for CPUs without the SHA-1 instructions. |
| `rust/beatmap_models` | Serde models of the Info.dat formats, `v2` for V2 and V3 maps and `v4`. Only data. |
| `rust/song_load_rs` | Song loading: finding, comparing, checking, hashing, timing, keeping and deleting levels, on several threads, and the cache. No il2cpp, so it is tested on a PC. |
| `rust/songcore` | The Rust core, all that needs the game: creating level objects, running refreshes and their events, the level packs, characteristics, capabilities, play button, level select, hooks and Zenject services. An rlib. |
| `rust/songcore_ui` | `libsongcore.so`: the entry points, the C ABI in `api`, the `songcore_rs_*` functions the C++ calls in `ffi`, and the `build.rs` that compiles `cpp` into the library. |

The library is `songcore`, so `songcore_ui` names the core crate
`songcore_core` in its code. rustc exports every `no_mangle` name it links,
so the C ABI and the modloader entries need no export map; the
`songcore_rs_*` and `sc_*` names are mod-internal and visible only because
of that.

## Reference

The original C++ mod is on `main`. It is the specification for the port. Read it there,
for example with `git show main:src/Utils/Hashing.cpp`.

## Game access

Hooks use [quest-hook-rs](https://github.com/QuestPackageManager/quest-hook-rs) and
`bs_cordl`. `#[hook]` checks the declared types against the game's method when it
installs. A mismatch logs `Failed to install Rust hook <name>` and leaves the method
alone, so check the log after a game update.

`rust/songcore/src/beatmap` wraps the game's levels, level packs, repositories and levels model, to
give them methods: `GameLevel`, `LevelPack`, `LevelsRepository` and `LevelsModel`. A wrapper is the same
object as the `bs_cordl` type, so it needs no copy. `of` wraps one, and `type_cast` goes back.

A hook gives every parameter its `bs_cordl` type, also those that it only forwards, so that the
check covers the whole signature.

`rust/songcore/src/hooks` has one module per feature, grouped as in `src/Hooks` on `main`.

A hook that needs state is an `#[affinity_hook]` from lapiz_rs instead, with the Zenject
service that has the state in `#[inject]`. It works the same, but lapiz installs it when
the container starts and removes it when that is disposed. It can also be `final`, which
quest-hook-rs's cannot. If flamingo refuses such a hook, lapiz stops the game.

## `bs_cordl`

`rust/songcore/Cargo.toml` takes the bindings (almost all of them;
`rust/songcore_ui/Cargo.toml` names the handful the C ABI hands out) from
[bs-cordl-rust](https://github.com/QuestPackageManager/bs-cordl-rust). The tag there picks the
game version, and Cargo fetches it.

`#[hook]` uses quest-hook-rs's `flamingo` backend, so it chains with other mods' Flamingo
hooks on the same method. PC builds use `retour`.

- The crate's `quest_hook` dependency must use the same URL as `rust/songcore/Cargo.toml`,
  with no `rev` in either, so that Cargo builds one copy. It also needs
  `default-features = false` and `il2cpp_v39`.
- Each class a crate names needs its feature in that crate's `Cargo.toml`.

## Custom types and BSML

Rust registers no game classes. What the game must see as a SongCore class, or what needs a
BSML layout, stays a `custom-types` class in `cpp`. The state and logic of those classes live
in Rust, so their C++ is thin: call `songcore_rs_*`, or raise the event. The other way,
`cpp/src/RustBridge.cpp` has the few `sc_*` functions that Rust calls: startup, making
objects of SongCore's classes, and decoding images with BSML.

C++ makes the objects of these classes, so Rust needs no copy of a class only to make one.
`beatmap/level.rs` gives `sc_new_level` a `sc_level_args`, which `bridge.rs` declares as `LevelArgs`, and
`beatmap/pack.rs` calls `sc_new_level_pack`. Keep the fields of the two structs the same.

State belongs to a service, not to a static. C++ registers the class, and Rust declares the
same one with `unsafe_impl_reference_type!`, so that Rust can resolve it and inject it into
hooks. Both sides assert its size; keep the fields the same.

| Class | Container | State |
| --- | --- | --- |
| `RuntimeSongLoader` | App | One pointer that owns a Rust `songs::SongLoader`: the levels, packs, characteristics, refresh requests, icons of levels, songs that levels have loaded, and main-thread executor. |
| `PlayButtonsUpdater` | Menu | What the selected level says about playing it, for `play_buttons.rs` and `hooks/play_buttons.rs`. |
| `NavigationControllerUpdater` | Menu | The menu's controllers and which change is the newest, for `song_list.rs`. |
| `ObstacleMergingOverride` | Menu | Whether the map that the game is preparing keeps its obstacles unmerged. `hooks/obstacle_merging.rs` sets and reads it. |
| `OneSaberOverride`, `RotationSpawnLinesOverride` | GameCore | Plain fields, which `overrides.rs` fills in from the level being played. |

Statics are only for the mod API, which mods use before the App container exists and across soft
restarts: what mods register (`registry`), their event subscriptions (`MOD_EVENTS` in `api.rs`, and
those in `registry` and `level_select.rs`), the config with the level paths that mods add,
`SongLoader::current()`, a weak reference to the running loader for the C ABI, which has none to pass,
and `EARLY` next to it, the mods that asked for a refresh before there was a loader.

- Never keep an il2cpp object outside a managed field. The garbage collector cannot see
  Rust's heap.
- A `SafePtr` only stops the garbage collector. Unity still unloads an asset, such as a sprite, that it
  cannot reach from the fields of the game's objects. Keep one in such a field too, as `IconCache` does
  with the dictionary that `icons.rs` fills, or set `HideFlags::DontUnloadUnusedAsset`.
- Store a reference in a field of a game object with `set_field!`, which calls `write_barrier` on it.
- `custom_types::Register::AutoRegister` and `BSML::Init` run in `sc_install`, from
  `rust/songcore_ui/src/startup.rs`.
- Do not hold a state lock across a bridge call into UI code. BSML calls back.

## Song loading

[song-loading.md](song-loading.md) is the specification. In short:

- `song_load_rs` compares the disk with the immutable `Library`, and loads what changed. A `Level` has
  all that its files say: the same `Info` for every format, the custom data that SongCore reads, the ID
  and the song's length.
- `songcore/src/songs` runs one refresh at a time and makes a `CustomLevel` from each `Level`: the same,
  with the game's objects. It then replaces the library and the packs and runs the events, in one frame.
- Zenject runs the C++ `RuntimeSongLoader`: its constructor makes the Rust `SongLoader`, which resolves
  the game's objects, `Initialize` starts the first refresh, and `Dispose` ends the work. The Rust loader
  is freed when the object is collected and no work has a reference to it. C++ that injects the class
  passes it to `songcore_rs_*` functions. SongCore's own UI uses the C ABI for the rest.

Async code runs in two places:

- `SongLoader::main` is lapiz's `UnityExecutor`, bound into the App container. Everything
  that runs an event goes through it. A soft restart disposes that container, which cancels
  its work, so a refresh stops when its game is gone.
- `SongLoader::background` is a Tokio runtime from lapiz, whose threads are attached to il2cpp.

Do not block the main thread on async work, which may need the main thread itself. Hold
il2cpp objects across an `.await` only in a `SafePtr`.

## Services

`rust/songcore_ui` starts Zenject: `rust/songcore/src/services.rs` says which service
goes in which location and in what order, because Zenject constructs, initializes and
ticks in binding order. `zenject.rs` installs through lapiz_rs, which links lapiz
itself, and binds into the container lapiz_rs passes it. A bind looks the C++ class up by
the namespace and name in its `DECLARE_CLASS_CODEGEN`, so renaming a service class means
changing `Service::class_name` too. A class it cannot find is logged and not bound.

## Public API

The headers in `shared/` are a C ABI. They replace the C++ `SongCore::API` headers, so mods
that used those headers must move to them. `rust/songcore_ui/src/api.rs` implements them. Keep
the headers and that file the same.

| Header | Contents |
| --- | --- |
| `songcore.h` | Includes all the others. |
| `common.h` | `SongCoreStr`, `songcore_event_kind` and the string visitor. |
| `capabilities.h` | Capabilities. |
| `play_button.h` | Mods that disable the play button. |
| `characteristics.h` | Custom characteristics. |
| `levels.h` | `songcore_level`, and `songcore_library` to find levels in. |
| `loading.h` | Refreshing, deleting, the events for both, level packs of mods and level paths. |
| `level_select.h` | The level selected event. |

Each header includes what it needs, so a mod can include only the headers it uses.

- A `songcore_level` is a reference-counted loaded level, and a `songcore_library` has all of them.
  Callbacks borrow both, and a library lends its levels. `songcore_library_current` returns a held
  library, to release with `songcore_library_release`.
- Strings are UTF-8 `SongCoreStr` values with a length and no terminator.
- An event function returns a subscription handle. Give it to the matching `songcore_off_*`
  function to unsubscribe.
- The level details are the raw `Info.dat` text from `songcore_level_info`. The C++ API
  gave parsed save data instead.

## Port status

Everything on `main` is ported, with every hook, except what must stay C++:

| C++ | Why |
| --- | --- |
| The class declarations and their shims | Only `custom-types` registers classes with il2cpp. |
| `sc_new_level`, `sc_new_level_pack` | They make objects of those classes. |
| `LevelSelect` | It subscribes to C# events, and neither quest-hook-rs nor lapiz_rs can make a delegate. |
| `ColorsOptions`, `DeleteLevelButton`, `ProgressBar`, `RefreshSongButton`, `RequirementsListManager` and the built-in icons of `IconCache` | BSML UI. |
| `sc_sprite_from_array`, `sc_icon_from_array` | BSML decodes the images. |

These were thought to block a port, and do not:

- `bs_cordl` has no compiler-generated structs, such as the state machine of an async method. A hook
  can still name one as `Outer/<Method>d__32`, with a Rust struct that has its layout. See
  `LoadBeatmapData` in `hooks/song_loading.rs`.
- State that C++ kept in globals for its hooks is in an injected service.
- BSML's `MainThreadScheduler` is an async function on `SongLoader::main` that awaits `yield_now()`.

Nothing that uses il2cpp has run on a headset yet.

## Building and checking

The mod needs, besides the usual `qpm2` setup:

- the nightly toolchain in `rust/rust-toolchain.toml`,
- `cargo ndk` for `qpm2 s build`, which builds `-p songcore_ui` and leaves the library
  for `scripts/strip.py`,
- `qpm2` on `PATH`, or `QPM2_PATH` set to it, for the build scripts of `flamingo_rs`,
  quest-hook-rs and `rust/songcore_ui/build.rs`,
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` if your git config rewrites GitHub URLs to SSH.

`cargo test -p song_load_rs` tests song loading on the PC.

Known differences from the C++ in hashing and audio:

- Where the C++ reads uninitialized memory (Ogg files under 4096 bytes, WAV files under
  44 bytes), Rust reads zeros.
- A zero WAV block size is undefined behaviour in C++. Rust copies what AArch64 does.
- If `is_regular_file` fails on an OS error such as denied permission, C++ throws.
  In Rust, the level does not load until the next try.
- Log messages are not all identical.
- A song whose audio file does not give a length has length 0. The C++ used the time of the
  last note or event in a map, which is not the song's length.

## Same hashes as PC

The level ID must match [PC SongCore](https://github.com/Kylemc1413/SongCore), so shared
playlists and leaderboards find the same map.

A level only needs its song. PC skips other files that are missing and hashes the rest, also the
lightshow of a missing beatmap, and so does Rust. The C++ rejected such levels.

Windows also resolves filenames that Quest may not: different casing on a case-sensitive
filesystem, or `\` as a separator. Rust treats those files as missing.

## Differences from `dev/rust`

That branch predates the QPM2 migration, so this one starts from `main` and takes its
crate layout and Corrosion setup. Its hashing and audio code would have changed results:

- The hash was lowercase. C++ writes uppercase, and the hash is part of the level ID.
- `Info.dat` was tried before `info.dat`.
- A missing V4 audio file was skipped instead of failing the hash.
- An empty lightshow filename failed the hash.
- A difficulty with a missing beatmap still hashed its lightshow.
- Audio length came from `symphonia`, which is a different algorithm from ours.

## Not verified

Nothing that touches il2cpp has been run on a headset with the `flamingo` backend or
since the C++ was removed.
