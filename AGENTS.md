# Developing SongCore

SongCore is a Beat Saber mod for Quest that loads custom songs. It is written in Rust. C++ is
only the glue for what Rust cannot do: `custom-types` classes and BSML UI.

This file has the rules for changing the code. [docs/rust-interop.md](docs/rust-interop.md)
explains the design in detail, and [docs/song-loading.md](docs/song-loading.md) specifies song
loading. [docs/song-loading-target.md](docs/song-loading-target.md) has what is still to come for
it, and why the design is as it is. Update them when you change the design.

## Rules

1. Write new code in Rust. Add C++ only for a `custom-types` class or BSML, and keep it a shim.
2. Keep state in structs that Zenject owns. Statics are only for the mod API.
3. Use an affinity hook when the hook needs state, and a plain hook when it does not.
4. Use lapiz for async work. Never block the main thread.
5. Call the game through `bs_cordl`. Avoid the raw IL2CPP API and `unsafe`.
6. Create IL2CPP objects only when the game needs them.

## Where code goes

| Path | Put here |
| --- | --- |
| `rust/beatmap_models` | Serde structs for the `Info.dat` formats. Only data. |
| `rust/song_load_rs` | Finding, loading, hashing and storing songs. No IL2CPP, so it is tested on a PC. |
| `rust/songcore` | Everything that touches the game: hooks, services, level objects, events. |
| `rust/songcore_ui` | The final library: entry points, the C ABI (`api.rs`) and the functions C++ calls (`ffi.rs`). |
| `cpp` | `custom-types` classes, BSML UI and the bridge. |
| `shared` | The public C ABI headers that other mods use. |

If code does not need the game, put it in `song_load_rs` and test it. `songcore` then converts
the result into what the game wants.

## Hooks

Hooks are in `rust/songcore/src/hooks`, one module per feature. Each module has an `install`
function, which `hooks/mod.rs` calls.

### Plain hooks

Use `#[hook]` from quest-hook-rs when the hook needs only its arguments. It stays installed for
the life of the process. Call the module's `install` from `hooks::install`.

```rust
pub fn install() {
    install!(environment_by_serialized_name);
}

#[hook("", "EnvironmentsListModel", "GetEnvironmentInfoBySerializedName")]
fn environment_by_serialized_name(
    this: &mut EnvironmentsListModel,
    serialized_name: Gc<Il2CppString>,
) -> Gc<EnvironmentInfoSO> {
    let found = environment_by_serialized_name.original(this, serialized_name);
    // ...
    found
}
```

### Affinity hooks

Use `#[affinity_hook]` from lapiz when the hook needs state. `#[inject]` names the Zenject
service that has it. Lapiz installs the hook with the container and removes it when the container
is disposed. Call the module's `install` from `hooks::install_app`, `hooks::install_menu` or
`hooks::install_game_core`, whichever container has the service.

```rust
pub fn install(container: &mut DiContainer) {
    install_in!(container, note_was_spawned);
}

#[affinity_hook(BeatLineManager::HandleNoteWasSpawned, final)]
#[inject(RotationSpawnLinesOverride)]
fn note_was_spawned(this: &mut BeatLineManager, note: Gc<NoteController>) {
    let level = note_was_spawned.injected();
    if !level.as_ref().is_some_and(RotationSpawnLinesOverride::hides) {
        note_was_spawned.original(this, note);
    }
}
```

Give the method as its `bs_cordl` path, so that the compiler checks the signature. An overload or a
constructor also needs its C# name, such as `method = ".ctor"`. Put `#[untyped]` on a parameter with
one of our own types, such as `Difficulty`. That one is only checked when the hook installs.

### For both

- Give parameters and results their `bs_cordl` types. The signature is checked against the game
  when the hook installs.
- Call `original` unless the feature must replace the game's method. Skipping it also skips the
  other mods' hooks that are closer to the original. If an affinity hook must skip it, make the
  hook `final`, so that it is the closest one.
- On an error, log it and fall back to `original` or its result where you can. Do not panic: a
  panic aborts the game.
- A plain hook that does not install is logged and left out. An affinity hook that flamingo
  refuses stops the game. Check the log after a game update.

## State and Zenject

Do not add static singletons. A soft restart makes new Zenject containers, and state in a static
would survive it. Put state in a struct that a Zenject service owns, and inject the service where
it is needed.

| Container | Lives for | Example |
| --- | --- | --- |
| App | One run of the game, until a soft restart | `RuntimeSongLoader`, which owns the Rust `SongLoader` |
| Menu | The menu | The UI services |
| GameCore | One play of a level | `OneSaberOverride` |

- In an affinity hook, get the loader with `SongLoader::of(hook_name.injected())`.
- `SongLoader::current()` is for the C ABI only, which has no container.
- Statics are only for the mod API: what mods register, their event subscriptions and the config.
  Mods use these before the App container exists, and keep them across a soft restart. A new static
  needs that reason, in a comment. Internal state never goes in one.
- An event that SongCore raises belongs to the service, as in `songs::Events`. The service passes
  it on to the static that has the mods' subscriptions.

## C++ glue

Rust does not create game classes. C++ registers them with `custom-types`, and Rust has the
logic and the state. A C++ method should do little more than call Rust.

To add a service with state in Rust (`OneSaberOverride` is a small example to copy):

1. Declare the class in `cpp/include` with `DECLARE_CLASS_CODEGEN`, and add a `static_assert` on
   its size. Put `DEFINE_TYPE` and the shim methods in `cpp/src`, where the build finds every file.
2. Mirror the class in `rust/songcore` as a `#[repr(C)]` struct that starts with an
   `Il2CppObject`. Use `unsafe_impl_reference_type!` and assert the same size. The fields must
   match the C++ ones exactly.
3. Export what C++ calls as `songcore_rs_*` functions in `rust/songcore_ui/src/ffi.rs`, and
   declare them in `cpp/include/songcore_rs.h`.
4. Add the class to `Service` in `zenject.rs`, and bind it in `services.rs`. Zenject creates
   and initializes services in binding order.

A service whose state is not needed by Rust skips step 2.

When Rust needs something that only C++ can do, add a small `sc_*` function. Its three places
must agree: `cpp/include/songcore_bridge.h`, `cpp/src/RustBridge.cpp` and
`rust/songcore/src/bridge.rs`. Do not hold a lock while calling one that runs UI code, because
BSML calls back.

## Async

| Work | Run it with |
| --- | --- |
| Needs the main thread: Unity's APIs, events for mods | `songs.main`, lapiz's `MainThreadScopedExecutor`: `run(..).await` for a result, `spawn(..)` without |
| Background work | `songs.background.spawn`, on the loader's Tokio runtime from lapiz |
| Files | One `spawn_blocking` with `std::fs` for all requests that belong together, as `tokio::fs` changes the thread for each one. Make few requests for a level's files, and look them up in the open folder, see [song-loading.md](docs/song-loading.md#file-requests) |
| Blocking or heavy work, such as hashing | `blocking(..).await` from `runtime.rs`, or `spawn_blocking` from Tokio in `song_load_rs` |
| A C# `Task` for the game | `.into_il2cpp_task()`, or `completed_task` if the value is ready |

```rust
let songs = self.clone();
let deleted = self.main.run(async move { songs.start_refresh() }).await?;
blocking(move || delete_files(&deleted)).await;
```

- Write a job as one async function that reads from top to bottom, and goes to the main thread as
  rarely as it can. `songs/refresh.rs` has a diagram of the refresh.
- Use what Tokio and `futures-util` have, such as `buffer_unordered` for a limit, instead of helpers
  of our own.
- Do not start threads yourself. A thread must be attached to IL2CPP before it uses the game,
  and lapiz's runtime does that.
- Show and check where code runs with `assert_main_thread` and `assert_background_thread` from
  `runtime.rs`, with a line above that says why if that is not obvious. Debug builds check them. A
  release does not. Put one at the start of:
  - code that calls a Unity API that is not thread-safe, such as making a sprite or a
    `ScriptableObject`, or `Random`. These matter most, because such code does not work elsewhere.
  - code that changes what the game reads on the main thread without a lock, or that runs events.
  - each step of a job that changes threads, such as those in `songs/refresh.rs`.
  - code that blocks or takes long, with `assert_background_thread`.

  Reading the fields of a Unity object or calling the game's plain C# methods works on any thread.
- Never block the main thread on async work. That work may need the main thread, which would
  deadlock.
- To wait on the main thread, `.await` in a loop with `yield_now()`, which continues next frame.
- Work on `songs.main` is cancelled by a soft restart. Treat that error as a normal end.
- Do not hold a lock across an `.await`.

## Using the game's types

Use `bs_cordl` for the game's classes, fields and methods. With quest-hook-rs, it gives you typed
and checked access. If you are about to look up a class by name, invoke a method by hand,
transmute or do pointer arithmetic, look for the binding first.

- For levels, level packs, repositories and the levels model, use the wrappers in
  `songcore/src/beatmap`, and add methods there instead of using the game's private fields elsewhere.
  Hook signatures keep the `bs_cordl` types. Wrap the value inside the hook with `of`.
- Each class needs its feature in the `Cargo.toml` of the crate that names it. A missing type is
  usually a missing feature.
- A reference that may be null is a `Gc<T>`. One that is never null is a `NonNullGc<T>`.
- **Never write `Option<NonNullGc<T>>`. Use `Gc<T>`**, also for what a function returns. Return
  `Gc::null()` for nothing.
- Check for null once, with `as_nonnull` where a value comes from the game or a mod, and pass the
  `NonNullGc` on. If a `Gc` cannot be null there, such as a string that we made, use it directly
  without `as_ref`. Using a null `Gc` directly panics, which aborts the game.
- The garbage collector does not see Rust's heap. Keep an object there, or across an `.await`,
  only in a `SafePtr`. A local variable does not need one, because the collector sees the stack.
- Store a reference in a field of a game object with `set_field!(object.field = value)`. It calls
  `write_barrier`, without which the garbage collector may free what you stored.
- In functions that return `anyhow::Result`, end every IL2CPP call with `.exception_text()?`.
  A plain `?` also compiles, but keeps the exception where the collector may free it. Write one
  call per line, without null checks between the links:

```rust
container
    .BindInterfacesAndSelfTo_Type1(type_object(class)?)
    .exception_text()?
    .AsSingle()
    .exception_text()?
    .NonLazy()
    .exception_text()?;
```

`unsafe` belongs at the C++ and C ABI boundary: `ffi.rs`, `api.rs`, calls to `sc_*` functions and
the mirrors of C++ classes. Elsewhere it should be rare. Keep each block small, with a
`// SAFETY:` comment that says why it is sound.

## Data and style

- Parse JSON with serde structs in `beatmap_models`. Do not pick members out of a
  `serde_json::Value` by hand, and do not use Newtonsoft.
- Many tools write map files, so a missing or mistyped member takes its default.
- Level hashes must match PC SongCore. They are part of the level ID, which playlists and
  leaderboards use.
- Order a file like this: module docs, `mod`, imports, macros, constants, statics, types, functions,
  tests. Each type is followed by its `impl`s, and `install` is the first function. Imports are in
  three sorted groups: `std`, other crates, and this crate. In files with `// Section` comments, such
  as `api.rs`, this holds for each section. A macro that modules use goes before their `mod`.
- Prefer concrete structs to type aliases, and to traits with one implementation.
- Keep comments short, and say why rather than what.
- If you change `shared`, change `rust/songcore_ui/src/api.rs` with it. Other mods depend on it.

## Building and testing

You need QPM2, `cargo ndk`, Python 3 and the nightly toolchain from `rust-toolchain.toml`.
`qpm2 restore` fetches the C++ dependencies. See [README.md](README.md) for the first setup.

```sh
# On the PC
cargo test --locked -p beatmap_models -p song_load_rs -p sha1_neon
cargo check --locked --workspace

# For the Quest
qpm2 s build-debug   # quick build
qpm2 s build         # release build
qpm2 s copy          # debug build, copied to the headset
qpm2 s log           # the mod's log
qpm2 qmod zip        # the installable SongCore.qmod
```

After adding a dependency or a `bs_cordl` feature, run `cargo check` once without `--locked`.

`cargo check` on a PC does not compile the C++. If you changed C++ or the bridge, also build for
Android. Neither shows that a hook works: that needs a headset. If you did not test on one,
say so in the pull request.

### Tests

- Test the behavior that is expected, such as the known hash of a level and its files. Take expected
  values from a source other than the code under test, such as PC SongCore.
- Hooks, custom types and BSML need a test in the game. Ask the user how they test, and before you
  install a build on a headset or start the game.
- Write test reports in HTML. Give the commit or the MD5 of the library, what passed, what failed and
  what was not tested. Count something as tested in the game only if it ran there.
- If you add a crate that can be tested on a PC, add it to the test step in
  `.github/workflows/build-ndk.yml`.

## Git

- Commit and push only when the user asks. Make one commit per area of concern.
- Pull with `git pull --rebase`. After a rebase, push your own branch with
  `git push --force-with-lease`. Use a plain `git push` for `main` and for branches that others use.
- Read the commits that a pull brings in before you push. Keep the work of others when you resolve a
  conflict, and ask the user if both sides changed the same behavior.
- Stage files by name. `qpm2` writes `extern.cmake` and `qpm_defines.cmake`, which do not belong in a
  commit.
- A pull request must say that AI was used, see [CONTRIBUTING.md](CONTRIBUTING.md#use-of-llms). If the
  user's own instructions keep you from writing that, remind the user to add it.
