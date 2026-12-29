# songcore

The part of SongCore that touches the game. It turns the levels that
[`song_load_rs`](../song_load_rs/README.md) loads into the game's objects, shows them in the menu, and
changes how the game plays them.

It is a Rust library, not the mod itself. [`songcore_ui`](../songcore_ui) links it into
`libsongcore.so`, with the C++ and the C ABI for other mods.

## Where it fits

An arrow means "calls".

```mermaid
flowchart TD
    mods["Other mods"]
    game["Beat Saber"]

    subgraph lib["libsongcore.so"]
        ui["<b>songcore_ui</b><br/>startup, C ABI (api.rs),<br/>functions for C++ (ffi.rs)"]
        cpp["<b>cpp</b><br/>custom-types classes, BSML UI"]
        core["<b>songcore</b><br/>hooks, services, level objects"]
        load["<b>song_load_rs</b><br/>finds, loads and hashes levels"]
    end

    mods -->|"shared/*.h"| ui
    game -->|"modloader entry points"| ui
    game -->|"Zenject, Unity"| cpp
    game -->|"hooked methods"| core
    cpp -->|"songcore_rs_*"| ui
    ui --> core
    core -->|"sc_*"| cpp
    core -->|"bs_cordl"| game
    core --> load
```

Only C++ can register new game classes, so each class that Zenject or Unity must see is a small C++
shim. The logic and the state are in Rust.

## Inside the crate

```mermaid
flowchart TD
    services["<b>services, zenject</b><br/>bind the services and hooks"]
    hooks["<b>hooks</b><br/>one module per feature"]
    overrides["<b>overrides</b><br/>what the played level forces"]
    select["<b>level_select</b><br/>the level selected event"]

    subgraph songs["songs"]
        loader["<b>SongLoader</b><br/>state of one run of the game"]
        library["<b>Library of CustomLevel</b><br/>the loaded levels"]
        factory["<b>LevelFactory</b><br/>makes the game's objects"]
        packs["<b>Packs</b><br/>the level packs in the menu"]
        events["<b>Events</b><br/>refreshes, changes, deletions"]
    end

    chars["<b>characteristics</b><br/>the game's and those of mods"]
    statics["<b>registry, config</b><br/>what mods register, settings"]

    services --> hooks
    services --> loader
    services --> overrides
    hooks --> loader
    hooks --> overrides
    overrides --> loader
    select --> loader
    loader --> library
    loader --> factory
    loader --> packs
    loader --> events
    loader --> chars
    loader --> statics
    chars --> statics
    packs --> statics
```

| Module | What it does |
| --- | --- |
| [`songs`](src/songs) | The loaded levels: refreshing, deleting and finding them |
| [`hooks`](src/hooks) | Changes to the game's methods |
| [`services`](src/services.rs), [`zenject`](src/zenject.rs) | Which service and hook goes in which container |
| [`overrides`](src/overrides.rs) | What the level being played forces on the gameplay scene |
| [`characteristics`](src/characteristics.rs) | Keeps the game's list of characteristics in step with the registered ones |
| [`registry`](src/registry) | What mods register: capabilities, characteristics, level packs, play button |
| [`play_buttons`](src/play_buttons.rs) | Disables the play buttons while the selected level cannot be played |
| [`song_list`](src/song_list.rs) | Updates the menu's song list when the levels change |
| [`icons`](src/icons.rs) | The icons in the folders of levels |
| [`level_select`](src/level_select.rs) | Tells mods which level the player selected |
| [`config`](src/config.rs) | The settings and the level folders |
| [`event`](src/event.rs) | Subscribers and unsubscribing |
| [`runtime`](src/runtime.rs) | The background threads |
| [`bridge`](src/bridge.rs) | The `sc_*` C++ functions that Rust calls |
| [`types`](src/types.rs) | Stand-ins for game enums that SongCore adds values to |

## Who owns the state

State belongs to a service that Zenject makes, so it ends with its container. A soft restart ends all
three containers and makes new ones.

```mermaid
flowchart LR
    subgraph process["Process: until the game closes"]
        plain["Plain hooks"]
        statics["registry, config,<br/>subscriptions of mods"]
        subgraph app["App container: until a soft restart"]
            rsl["RuntimeSongLoader<br/>owns the SongLoader"]
            subgraph menu["Menu container"]
                merging["PlayButtonsUpdater<br/>NavigationControllerUpdater<br/>ObstacleMergingOverride<br/>UI services"]
            end
            subgraph core["GameCore container: one play of a level"]
                saber["OneSaberOverride<br/>RotationSpawnLinesOverride"]
            end
        end
    end
```

- **A hook that needs state** is an `#[affinity_hook]`, which gets its service with `#[inject]`. It is
  installed and removed with the container.
- **A hook that needs none** is a plain `#[hook]`, installed once.
- **Statics** are only for the mod API, because mods use it before the App container exists.

## A refresh

`SongLoader` runs one refresh at a time. Those requested meanwhile become a single one after it.

```mermaid
sequenceDiagram
    participant C as Menu or mod
    participant B as Background threads
    participant L as song_load_rs
    participant M as Main thread

    C->>B: refresh(scope, done)
    B->>M: Start
    Note over M: Run refresh_started<br/>Read what levels need from the game
    M-->>B: Game, levels to delete
    Note over B: Delete those files
    B->>L: LevelLoader::refresh
    Note over L: Scan the folders<br/>Load what changed<br/>Make a CustomLevel from each
    L-->>B: New library, what changed
    B->>M: List the packs of the game and mods
    M-->>B: Packs
    Note over B: Sort the levels into packs<br/>Fill new repositories
    B->>M: Commit, in one frame
    Note over M: Replace the packs and the library<br/>Run library_changed, refresh_ended
    M-->>C: done(outcome)
```

- The main thread only does the three short steps, so the game does not stutter.
- A `Library` never changes. A refresh replaces it, so whoever holds the old one can keep reading it.
- If nothing changed, the commit only ends the refresh.
- A timer also refreshes the WIP levels every 5 seconds, except while a level is played. It runs no
  refresh events.
- A soft restart cancels the refresh. The next `SongLoader` starts with one of its own.

## Playing a level

1. The menu shows the packs of `Packs`, which list the game object of each `CustomLevel`.
2. The game asks for a level by its ID. `hooks/song_loading.rs` answers from the library, and
   `CustomLevel::data` makes the list of files to play, the first time only.
3. `hooks/gameplay_colors.rs` applies the level's colors as the game sets up the gameplay scene.
4. The services in `overrides` read the level when the GameCore container is made, and the hooks that
   inject them apply it.

## Changing it

| To | Do this |
| --- | --- |
| Change a game method | Add the hook to the module of its feature in `hooks`, or add a module and call its `install` from `hooks/mod.rs` |
| Add a service | Add it to `Service` in `zenject.rs` and bind it in `services.rs`. It also needs a C++ class |
| Add something for mods | Add it here, then to `api.rs` in `songcore_ui` and the headers in `shared` |
| Add work that does not need the game | Put it in `song_load_rs`, where it can be tested on a PC |

`cargo check -p songcore` checks the types on a PC. Whether a hook works can only be seen on a headset.

## More

- [AGENTS.md](../../AGENTS.md): the rules for the code, with examples of hooks and services
- [rust-interop.md](../../docs/rust-interop.md): how Rust, C++ and the game work together
- [song-loading.md](../../docs/song-loading.md): the specification of song loading
