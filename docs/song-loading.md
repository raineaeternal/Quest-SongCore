# Song loading: specification

How SongCore finds custom levels on disk, loads them and gives them to the game. This describes
the code as it is, except for [Planned optimizations](#planned-optimizations).
[rust-interop.md](rust-interop.md) covers the build, the C++ bridge and the rest of the mod, and
[AGENTS.md](../AGENTS.md) has the rules for changing the code.

## Goals

- The game stays responsive. Disk and CPU work never runs on the main thread.
- A level's ID is the same as on PC, so playlists and leaderboards find the same map.
- One bad level never stops the others from loading.
- Loading does not need the game, so it is tested on a PC.

## Overview

```
 roots ──> find ──> load each level ──> make game objects ──> fill packs ──> publish ──> events
           └────── song_load_rs ─────┘  └───────────────── songcore ─────────────────────────┘
```

| Type | Crate | Role |
| --- | --- | --- |
| `v2::Info`, `v4::Info` | `beatmap_models` | An `Info.dat` as serde reads it. |
| `BeatmapSource` | `song_load_rs` | Reads a level's files, from a folder or a zip. |
| `Info`, `LevelDetails` | `song_load_rs` | What the `Info.dat` says, the same for every format. |
| `Level` | `song_load_rs` | One loaded level. No game objects. |
| `SongCache` | `song_load_rs` | Remembers hashes and lengths. |
| `LevelLoader` | `song_load_rs` | Finds and loads levels asynchronously. |
| `Library<T>` | `song_load_rs` | Keeps the loaded levels and looks them up. |
| `RefreshQueue` | `song_load_rs` | Decides when a refresh runs. |
| `CustomLevel` | `songcore` | A `Level` with its game objects. |
| `LevelFactory` | `songcore` | Makes a `CustomLevel` from a `Level`. |
| `Packs` | `songcore` | The level packs and the repository that has them. |
| `SongLoader` | `songcore` | Owns all of the above for one run of the game. |
| `RuntimeSongLoader` | C++ | The Zenject service that owns the `SongLoader`. |

## Lifetime

1. Zenject creates `RuntimeSongLoader` in the App container. Its constructor makes the Rust
   `SongLoader`, which resolves the game's services.
2. `Initialize` makes it the current loader for the C ABI and starts a full refresh.
3. `Dispose` clears the current loader and forgets every level.
4. The `SongLoader` is freed once the C++ object is collected and no work refers to it.

A soft restart does this again with a new container and a new `SongLoader`. It also cancels the
old loader's work on the main thread. If the `SongLoader` cannot be made, the error is logged,
the hooks leave the game's behavior alone and no custom levels load.

## Refreshing

A **full** refresh loads every level again and replaces the library. A **quick** refresh loads
only paths that are not in the library and adds them.

Only one refresh runs at a time. Those requested meanwhile become a single refresh after it,
which is full if any of them was. Each caller gets a `Completion`, which is done when the refresh
that covers its request ends, also if a soft restart cut that refresh short.

| Step | Thread | What happens |
| --- | --- | --- |
| 1 | Main | `songs_will_refresh` runs. The levels no longer count as loaded, and the count of tried levels is reset. |
| 2 | Blocking | The first time, the cache file is read. |
| 3 | Blocking | The roots are searched, all at once. |
| 4 | Blocking | Levels load, at most 8 at once. Each one tried advances the progress. |
| 5 | Blocking | The cache file is saved. |
| 6 | Blocking | `LevelFactory` makes the game objects, the library is updated and the packs are filled. |
| 7 | Main | The packs are published. |
| 8 | Main | `songs_loaded` runs with every level. After its handlers, the levels count as loaded. |

"Main" is `SongLoader::main`, lapiz's `UnityExecutor`. "Blocking" is Tokio's blocking threads, on
the runtime that lapiz attaches to il2cpp.

Progress is the number of levels tried, or already loaded, divided by the number found. It covers
steps 3 and 4 only.

## Finding levels

The roots are the configured folders, first the normal ones and then the WIP ones. In each root:

- Every folder with an `info.dat` or `Info.dat` is a level, at any depth, also inside another
  level.
- A folder whose name ends in `autosaves` is not a level, but its subfolders are searched.
- A symlinked folder can be a level, but is not searched further.
- A level found through two roots belongs to the first, which decides whether it is WIP.
- Zips are not levels yet. `BeatmapSource` can read them, but `FIND_ZIPS` is off until this is
  tested on a headset.

Folders without an `Info.dat`, and those that cannot be read, are logged and skipped.

## Loading a level

`Level::load` blocks and runs these steps. If one fails, the level is logged and left out.

1. Open the source. `info.dat` takes priority over `Info.dat`.
2. Read the `Info.dat`, which must be UTF-8.
3. Pick the format and parse it. See [below](#infodat).
4. Fail if there are no difficulties.
5. Unpack, if the source is a zip.
6. Fail if a file that the `Info.dat` names is missing: the song, the cover, the V4 audio data, a
   beatmap or a lightshow. An empty lightshow name means there is none.
7. Get the hash, from the cache or the files, and make the ID.
8. Get the song's length, from the cache or the audio file.

### Info.dat

The file is V4 if a `version` or `_version` of at least 4.0.0 is in its first 50 bytes, as in the
game. Otherwise it is read as V2, which V3 maps also use.

- It must be a JSON object. A leading byte order mark is ignored, and the last of a repeated key
  counts.
- A member that is missing, null or of the wrong type is its default. Invalid list items are left
  out.
- Names are case-sensitive.
- Environments: V2 can list them or name one for characteristics that rotate and one for the
  rest. V4 always lists them.
- Color schemes: a V2 color without alpha is opaque, and an absent color is clear. A V4 color is
  hex, and black if invalid. Before 4.0.1, both color overrides are on.
- Loudness is -6 LUFS if the file does not say.
- `LevelDetails` has every characteristic and every difficulty with a known name, also those
  without custom data.
- The custom data types are those in `v4`. The V2 structs only have the other names, and serde
  fills in the `v4` types from them.

The raw text stays in `Level::info_text`, so that mods can read their own custom data.

### Hash and ID

The hash is the uppercase SHA-1 of these files, one after the other:

- **V2:** the `Info.dat`, then each beatmap in the order listed.
- **V4:** the `Info.dat`, the audio data, then for each difficulty its beatmap and its lightshow.

The ID is `custom_level_<hash>`, with ` WIP` after it for a WIP level. **Changing what is hashed
changes the ID of every level it affects.**

### Length

The length in seconds comes from the Ogg or WAV file. If the file does not say, the length is 0.
That is not cached, so a replaced file is read again. The code never guesses a length from the
beatmaps.

## Cache

`CachedSongData.json` keeps the hash and length of each level by its path, in the format of the
C++ version.

- An entry counts only while the level's fingerprint is the same: the size XOR the modification
  time of each file directly in the folder, combined with XOR.
- `SongCache` implementations only store. The trait's `get_metadata` and `update_metadata` check
  the fingerprint.
- Callers read the fingerprint before they lock the cache, so that nobody waits for the disk.
- Entries for paths that no longer exist are dropped when the file is read or written.
- A malformed entry is dropped. If the whole file is unreadable, that is logged and an empty one
  replaces it. What was lost is computed again.

## Library

The library keeps `Arc`s of the levels by the path they were loaded from.

| Lookup | Matches |
| --- | --- |
| `by_path` | The path it was loaded from, or else the folder its files are in. |
| `by_id` | The whole ID, ignoring case. |
| `by_hash` | The hash, ignoring case. A WIP level wins over a normal one. |
| `all` | Every level, the WIP ones last. |

Each function locks only for its own duration, and no lock guard leaves the module.

## Game objects

Loading makes no il2cpp objects.

| Object | Made | Why |
| --- | --- | --- |
| `BeatmapLevel`, a C++ `CustomBeatmapLevel` | In step 6 of a refresh | The level packs list it. |
| `FileSystemBeatmapLevelData` | When the game or a mod first asks for it | Only opened levels need it. |

`LevelFactory` skips a difficulty, with a warning, if its characteristic or name is unknown or if
it is a duplicate. It leaves out a level with no usable difficulty, or with an environment index
that is out of range. An environment that the game does not have becomes the game's first normal
one, or the first circle one for characteristics that rotate.

A `CustomLevel` keeps its objects in a `SafePtr`, so they live as long as it does.

## Giving levels to the game

There are two packs, "Custom Levels" and "Custom WIP Levels", each sorted by song name. Publishing
runs on the main thread:

1. Remove our packs from the game's repository, and clear our own.
2. Add the two packs to ours.
3. `custom_level_packs_will_refresh` runs. Mods add their packs to our repository here.
4. Update our repository, and add all its packs to the game's.
5. `custom_level_packs_refreshed` runs.

`songcore_refresh_level_packs` runs only this, in a later frame.

These hooks answer the game from the library. They get the loader by injection:

| Hook | Behavior |
| --- | --- |
| `GetBeatmapLevelById`, `GetBeatmapLevel` | Fall back to the library if the game finds nothing. |
| `CheckBeatmapLevelDataExistsAsync` | Whether the library has the custom level. |
| `LoadBeatmapLevelDataAsync` | The level data, from the game's cache or the level. It is added to that cache, so the game can evict it. |
| `ReloadCustomLevelPackCollectionAsync` | Our repository, once no refresh is running. Follows the game's cancellation token. |

## Deleting

1. Find the level by path. If there is none, log it and finish.
2. `song_will_be_deleted` runs on the main thread.
3. Delete the level's files, in the background. A failure is logged.
4. Remove the level from the library.
5. `song_deleted` runs on the main thread.

The level packs still list the level until the next refresh.

## Interface for mods

`shared/loading.h` and `shared/levels.h` are the public C ABI for this.

- A `songcore_level` is an `Arc<CustomLevel>`. Callbacks borrow it. The `songcore_level_by_*`
  functions return a held one, which the caller releases. A held level stays valid after a
  refresh or deletion.
- The events above run on the main thread. Mods can subscribe before the game starts, and their
  subscriptions survive a soft restart.
- Before the loader starts, refreshing and deleting return a completion that is already done, and
  lookups return null.
- `songcore_completion_wait` blocks. On the main thread it would deadlock, because the refresh
  needs that thread.

## Planned optimizations

**None of this is implemented yet.** When a part is, move it to the section it changes. These are
changes to the current design. [song-loading-target.md](song-loading-target.md) is the design we
are working towards, and its first stage is 1 to 5 below.

On a headset, `/sdcard` is a FUSE mount, so every file request is slow. The number of requests
decides how long loading takes, more than hashing or parsing. The rule is to list each folder once,
and to look up a file only when the listing cannot tell.

### Fewer file requests

These only change `song_load_rs`. The first three come from Raine's commits `0a618f0` and
`cef53d0` on `dev/rust-interop-fern-rebased`.

1. **Search in parallel.** List several folders at a time, over all roots together, on the runtime
   that the loader already uses. The [CPU count](song-loading-target.md#threads) decides how many.
   The listing tells files from folders and finds the `Info.dat`.
   Look a file up only if it is a symlink, or an `info.dat` in another case.
2. **List a level once while loading it.** That one listing gives the fingerprint and says which
   files exist. A file that is not in it is still looked up, because it may be in a subfolder or
   differ in case.
3. **Save the cache without checking the levels just found.** Only the other paths are checked.
4. **Load from the search's listing.** The search passes on the names of a level's files, so
   loading does not list the folder again.
5. **Read the cache without checking its paths.** Saving already drops those that are gone.

The rules for [finding](#finding-levels) and [loading](#loading-a-level) levels and their IDs must
stay the same.

A prototype was measured on a PC with 500 levels of 9 files, all in the cache except on the first
start. A delay of 0.3 ms was added to each file request. That delay is a guess, so compare the
columns and do not expect these times on a headset.

| | Now | With 1 to 3 | With 1 to 5 |
| --- | --- | --- | --- |
| First start | 3.8 s | 0.65 s | 0.63 s |
| Normal start | 3.5 s | 0.46 s | 0.26 s |
| Quick refresh, nothing new | 2.6 s | 0.03 s | 0.03 s |
| File requests, normal start | 23,504 | 6,504 | 5,504 |

### Less work per refresh

These also change `songcore`, and have not been prototyped on this design.

6. **Refresh only some folders.** `songcore_update_levels` takes paths inside the roots, loads the
   levels in them again and forgets those that are gone, without searching elsewhere. Raine's
   `cef53d0` has this. Requests that wait together are combined: the widest search and all paths.
7. **Do not search after a delete.** The delete button starts a quick refresh, which searches every
   root. The library no longer has the level by then, so filling and publishing the packs is enough.
   The menu must still update its list, which it now does on `songs_loaded`.

## Known limits

- A quick refresh does not notice levels that were changed or deleted outside SongCore. That needs
  a full one. [Refreshing only some folders](#less-work-per-refresh) would also do.
- A level that is deleted while a full refresh runs can come back, if it was loaded already.
- The packs are filled in the background, while the menu may read them.
- Inside a `songs_loaded` handler, `songcore_are_songs_loaded` is still false.
- The fingerprint does not cover subfolders. If an `Info.dat` names a file in one, a change to
  that file alone keeps the old hash.
- The design has not been tested on a headset yet.

## Tests

`cargo test -p beatmap_models -p song_load_rs -p sha1_neon` covers parsing, finding, hashing, the
cache, the library, the queue and the loader on a PC. Nothing in `songcore` has automated tests: the
game objects, packs, events and hooks need a headset.
