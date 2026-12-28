# Song loading: specification

How SongCore finds custom levels on disk, loads them and gives them to the game. This describes
the code as it is. [song-loading-target.md](song-loading-target.md) has what is still to come and
why the design is as it is. [rust-interop.md](rust-interop.md) covers the build, the C++ bridge and
the rest of the mod, and [AGENTS.md](../AGENTS.md) has the rules for changing the code.

**None of this has run on a headset yet.**

## The idea

Every refresh is the same operation: compare the disk with the levels in memory, and apply the
difference.

```
 scan ──> compare ──> load ──> create ──> commit
 └────── song_load_rs ─────┘  └─── songcore ───┘
```

| Step | Input | Output |
| --- | --- | --- |
| Scan | Folders | Where levels are, and the names of their `Info.dat`s |
| Compare | The scan and the current library | Which levels to keep, load and forget |
| Load | New and changed levels | A `Level` for each. No game objects. |
| Create | Each `Level` | A `CustomLevel`, with the game's objects |
| Commit | All of the above | A new library, new packs and the events, in one frame |

Starting the game, pressing refresh, downloading a level and deleting one differ only in which
folders they scan and which levels they compare.

## Requirements

1. The game must stay responsive. Only events, the commit and what needs Unity objects run on the
   main thread.
2. Level IDs must match PC SongCore, so that playlists and leaderboards find the same map.
3. A level that did not change must not be loaded or created again.
4. The library, the packs and what mods are told must always agree with each other.
5. A level that fails must not affect another. A folder that cannot be read must not remove the
   levels that were loaded from it.
6. Everything but creating and committing must run in tests on a PC.

### File requests

File requests decide how long loading takes, because `/sdcard` is a FUSE mount. For a level whose
`Info.dat` names *n* files, these are the most that may be made:

| Case | List a folder | Look up a file | Open a file |
| --- | --- | --- | --- |
| Known level, not checked for changes | 1 | 0 | 0 |
| Known level, checked and unchanged | 1 | *n* + 1 | 0 |
| Cached level after a restart, not checked | 1 | 0 | 1 |
| Cached level after a restart, checked | 1 | *n* + 1 | 1 |
| Level that is not cached | 1 | *n* + 1 | *n* + 1, each once |

Only symlinks and missing files may cost more. No test checks these numbers, so keep them in mind when you change how
levels are found or read.

## Structure

| Part | Crate | Role |
| --- | --- | --- |
| `v2::Info`, `v4::Info` | `beatmap_models` | An `Info.dat` as serde reads it. |
| `scan` | `song_load_rs` | Finds out which folders are levels. |
| `beatmap` | `song_load_rs` | `BeatmapSource`: a level's files and their stamps, from a folder or a zip. Deletes levels. |
| `cache` | `song_load_rs` | Keeps stamps, hashes and lengths, and saves them. |
| `level` | `song_load_rs` | Reads, checks, hashes and times one level. |
| `library` | `song_load_rs` | The immutable library and its lookups. |
| `loader` | `song_load_rs` | `LevelLoader`: scans, compares and loads in parallel. |
| `open_folder` | `song_load_rs` | Lists a folder, and finds files in it while it is open. |
| `parallel` | `song_load_rs` | `run_all`, which runs the jobs on the threads. |
| `progress` | `song_load_rs` | How many levels are done. |
| `refresh` | `song_load_rs` | `Refreshed`: a new library and what changed. |
| `scope` | `song_load_rs` | `Scope`: what a refresh covers, and merging two. |
| `LevelFactory` | `songcore` | Creates the game's objects. |
| `Packs` | `songcore` | Prepares the level packs and gives them to the game. |
| `Events` | `songcore` | Tells the menu and mods. |
| `SongLoader` | `songcore` | Owns all of this for one run of the game, runs the refreshes and commits them. |
| `RuntimeSongLoader` | C++ | The Zenject service that owns the `SongLoader`. |
| `api.rs` | `songcore_ui` | The interface for mods. |

Other crates use `song_load_rs` from its root, not by these modules. Its
[README](../rust/song_load_rs/README.md) has an overview with examples.

`song_load_rs` has no settings of its own. `songcore` reads the config, and passes the folders, the
cache file and the thread count.

## Lifetime

1. Zenject creates `RuntimeSongLoader` in the App container. Its constructor makes the Rust
   `SongLoader`, which resolves the game's services and starts a Tokio runtime.
2. `Initialize` makes it the current loader for the C ABI, requests the first refresh, also for
   the mods that asked for one before, and starts the [WIP timer](#wip-levels).
3. `Dispose` [cancels](#cancelling) the refreshes and forgets every level.
4. The `SongLoader` is freed once the C++ object is collected and no work refers to it.

A soft restart does this again with a new container and a new `SongLoader`. If the `SongLoader`
cannot be made, the error is logged, the hooks leave the game's behavior alone and no custom levels
load.

## Data

### Library

The library is immutable. A refresh that finds changes makes a new one, and the commit replaces the
old one. There is none until the first refresh is committed.

`SongLoader` has an `RwLock<Option<Arc<Library<CustomLevel>>>>`, which is locked only to clone or
replace the `Arc`. Whoever asks several questions asks one library, so the answers fit together.

| Lookup | Matches |
| --- | --- |
| `loaded_from` | The path it was loaded from. |
| `by_path` | The same, or else the folder that its files are in. |
| `by_id` | The whole ID, ignoring case. |
| `by_hash` | The hash, ignoring case. A WIP level wins over a normal one. |
| `all` | Every level by path, the WIP ones last. |

### Stamps

A stamp tells whether something changed, without reading it. The level's `BeatmapSource` makes them,
because only it knows what the level is made of:

| Source | Stamps |
| --- | --- |
| Folder | One for the `Info.dat` and one for each file that it names, also in subfolders, by file name |
| Zip | One, for the zip itself |

```rust
pub enum Stamps {
    Files(BTreeMap<String, Version>),
    Zip(Version),
}

pub enum Version {
    File { size: u64, modified: i64 },
}
```

- A level is unchanged if its source gives the same stamps again, and none for the files that were
  missing. A folder must also still use the same name for its `Info.dat`.
- A file that does not exist has no entry.
- Files that the `Info.dat` does not name do not matter.
- A stamp is taken before the file is read. If the file changes meanwhile, the stamp does not match
  the next time.
- A source looks up each file once. Each refresh makes a new source for each level.
- Loading, comparing and the cache get stamps only from the source, and do not know about files. A
  source of another kind adds its own `Version`, such as a content hash.

### Cache

`LevelCache.json` has the stamps, hash and length of each level by its path. For a level that is
[checked](#requests), an entry counts if its stamps match. For any other, it always counts, and the level
gets the stamps of the entry. So [opening it](#opened-levels) shows whether the entry was outdated.

- The cache only stores and compares. It never touches a level's files.
- The file has a format number. If it is damaged or has another format, it is ignored and replaced.
- The C++ version's `CachedSongData.json` is neither read nor written, so the first start after the
  update hashes every level once.
- A refresh forgets the levels that are gone from what it scanned. It keeps those in folders that
  could not be read.
- It is saved only if it changed, to a temporary file that is then renamed, so a crash of the game
  cannot damage it. If that fails, the next refresh tries again.
- Saving does not wait until the file is on the disk (`fsync`), which takes longer than most refreshes. A
  headset that loses power may lose the file, and then hashes the levels again.
- An unknown length is remembered as 0, until a file of the level changes.
- It does not change while levels load, so the threads read it without a lock. The refresh adds the
  new entries at the end.

## Refreshing

### Requests

| Scope | Scans | Checks the files of levels |
| --- | --- | --- |
| `New` | Every root | Only WIP ones |
| `NewAnd` | Every root | WIP ones, and all in these folders |
| `Folders` | Only these folders, which must be in a root | All in them |

Every scope forgets the levels that are gone from what it scans. For that, listing a folder is enough: it
shows whether there is an `Info.dat`. Looking up the files of every level is slow and rarely finds
anything, so no scope does it. `NewAnd` is only what `New` and `Folders` become when they are merged.

| Caller | Scope |
| --- | --- |
| The start of the game | `New`. The library is empty, so it loads every level. |
| The player, with the refresh button | `New` |
| A mod that downloaded or changed levels | `Folders` |
| A mod that does not know what changed | `New` |
| [Opening a level](#opened-levels) whose files changed | `Folders`, with that level |
| Deleting | `Folders`, with the deleted level |
| The [WIP timer](#wip-levels) | `Folders`, with the WIP roots |
| A mod that registers or removes a [pack](#giving-levels-to-the-game) | `Folders`, without any |

One refresh runs at a time, because each starts from the library of the one before. `request` sends the
scope through a Tokio channel to `run_refreshes`, a task that runs as long as the game. When a refresh is
done, the task takes everything that arrived meanwhile and merges it into one refresh.

Each caller is told when the refresh that covers it has ended. Those who wait are in a list next to the
channel and not in it, so that [cancelling](#cancelling) can tell them at once.

### WIP levels

People edit WIP levels from outside the game, so nobody asks for a refresh. A timer in `SongLoader`
therefore refreshes the WIP roots 5 seconds after the last time. It is a normal refresh, so it does
nothing if nothing changed. But it is quiet: `refresh_started` and `refresh_ended` do not run, and the
menu does not show loading. Only `library_changed` runs, if there is a change.

- It skips its turn while a level is being played, because file access could drop frames. It also does
  while a refresh runs, and before the first one is done.
- A level that is still being copied may fail, or load incompletely. The next turn sees that its files
  changed, and loads it again.
- A level that fails is logged once, until its files change.
- Folders without a level are only logged when every root is scanned.

### Opened levels

When the game loads the data of a normal level, `SongLoader::check_opened` compares the level's stamps
with its files in the background. If they differ, it refreshes that level's folder, quietly as the timer
does. The game does not wait for this: it gets the data that is known, and the menu selects the new
version when it is there.

- Only the first time while the level is in the game's data cache, because then the game does not ask
  for the data again.
- While a level is being played, nothing is replaced. The change is found the next time it is opened.

### Threads

A refresh runs in the background, and goes to the main thread twice, for one frame each:

| Step | Thread | Function in `songs/refresh.rs` |
| --- | --- | --- |
| Run the events before it | Main | `start_refresh` |
| Delete, scan, compare, load, create, prepare the packs | Background | `find_changes` |
| [Commit](#commit) | Main | `commit` |
| Free the old library, and go on with the next refresh | Background | `refresh_once`, `run_refreshes` |

The background work has two layers:

| Layer | Does | Code |
| --- | --- | --- |
| Async | Decides what runs, waits for it, and can be cancelled | `LevelLoader::refresh`, `scan`, `run_all` |
| Blocking | One job from start to end, on one thread, with `std::fs`, and `rustix` for files in an open folder | A folder, from listing it to creating its level. Reading and saving the cache, making the library, deleting |

`run_all` in `parallel.rs` connects them. It starts up to 8 threads, and each takes the next folder when it is
done with one. That is more threads than the game has cores, because they mostly wait for files. They are the
blocking threads of the loader's own Tokio runtime, which lapiz attaches to il2cpp.

- Below the async layer, nothing is async. `tokio::fs` would change the thread for every request, which
  takes longer than most requests. The target has [the reasons](song-loading-target.md#async-and-blocking) and
  [the numbers](song-loading-target.md#performance-findings).

The threads share only what does not change, and return their results. The one exception is the
progress, a single `AtomicU64` with both the levels done and the total, so that the two always fit
together.

### Scan

- Every folder with an `info.dat` or `Info.dat` is a level, at any depth, also inside another level.
  If it has both, `info.dat` counts. Other spellings do not.
- A folder whose name ends in `autosaves` is not a level, but its subfolders are searched.
- A symlinked folder can be a level, but is not searched further.
- A root is not a level itself.
- A level found through two roots belongs to the first, which decides whether it is WIP. The normal
  roots come first.
- A folder that does not exist has no levels. One that cannot be listed is logged, and its known levels
  are kept.
- Zips are not levels yet. See [the target](song-loading-target.md#zips).

Each level is compared and loaded right after its folder is listed, on the same thread and while the rest
is still being scanned. The folder stays open for that, and its files are looked up in it. With full paths,
FUSE may look up every folder of the path again for each file.

The progress starts with the number of folders that could be levels, which listing the root shows. Folders
that turn out not to be levels are taken off, so the total can go down a little.

### Compare

| On disk | In memory | Result |
| --- | --- | --- |
| Yes | No | Load |
| Yes | Yes, and unchanged or not checked | Keep the same `Arc` |
| Yes | Yes, but changed | Load |
| No | Yes | Forget |
| Unknown, because a folder cannot be listed | Yes | Keep |

If a characteristic was registered or removed that a kept level uses, the level is created again from
its `Level`, without reading files.

Listing, comparing and loading a level are one job, so the source's stamps are used for both.

### Load

If a step fails, the level is logged and left out. A known level that no longer loads is forgotten.

A cached level that is not [checked](#requests) takes no stamps in step 3. It only looks up the files
that the cache has no stamp for, which are those that were missing.

1. Take the stamp of the `Info.dat` and read it, once. It must be UTF-8.
2. Pick the format and parse it. See [below](#infodat). Fail if there are no difficulties.
3. Take the stamps of the files that it names. Fail if the song is missing. Any other file may be, as in
   PC SongCore: a difficulty without its beatmap is left out, and without its lightshow or the V4 audio
   data, the level has none. Fail if no difficulty is left. `Level::missing` has the missing files.
4. Get the hash and the length from the cache, if its entry counts. Otherwise hash the files, with the
   text that was already read, and read the length from the audio file.
5. Unpack, if the source is a zip, because the game needs real files.

### Create

`LevelFactory` makes the game's objects for each level right after it loaded, in the same job. So levels
are created in parallel too, and the progress covers it. `song_load_rs` gets this step as a function,
and knows nothing about the game.

- **Plain C# objects can be made on any attached thread.** That is all a level needs: strings, arrays,
  dictionaries, `BeatmapBasicData`, `ColorScheme`, the preview data and the level itself. Each belongs
  to one thread until the commit.
- **Unity's APIs are for the main thread**, such as making a sprite. Reading the fields of a Unity object
  is not. What levels need from the game's `ScriptableObject`s is read once at the start of the refresh, in
  the background, into a `Game` that is shared read-only.
- **Shared C# collections are not changed in parallel.** Only the commit changes the packs.

`LevelFactory` skips a difficulty, with a warning, if its characteristic or name is unknown or if it is
a duplicate. It leaves out a level with no usable difficulty, or with an environment index that is out
of range. An environment that the game does not have becomes the game's first normal one, or the first
circle one for characteristics that rotate.

A level's `FileSystemBeatmapLevelData` is made when the game or a mod first asks for it, because only
opened levels need it. A `CustomLevel` keeps its objects in `SafePtr`s, so they live as long as it does.

### Commit

Everything slow is prepared before this, off the main thread: the new library, the sorted lists for the
packs, the [repositories](#giving-levels-to-the-game), and what was added and removed. Then, in one frame
on the main thread:

1. Replace the library.
2. Put the new contents in the packs and the repositories.
3. Run `library_changed`.
4. Run `refresh_ended`, and tell the callers.

If no level changed, only step 4 runs, except for the first refresh after the game starts. The old
library is dropped in the background, because freeing thousands of levels takes time.

### Cancelling

A soft restart cancels the refresh. No more levels start loading, those that are loading finish and are
dropped, and nothing is committed. What was hashed is still saved in the cache. `Dispose` tells every
caller that it was cancelled, so nobody waits forever. It also closes the channel, which ends the task.

## Deleting

Deleting is part of a refresh, so it cannot overlap with one.

1. `level_will_be_deleted` runs on the main thread. If the path has another level by now, nothing is
   deleted.
2. The level's files are deleted in the background.
3. A refresh of the level's folder runs and commits. `library_changed` has the level in `removed`.

If some files could not be deleted and the level still loads, it stays and the caller is told that
deleting failed.

## The level

### Info.dat

The file is V4 if its first `version` or `_version` is at least 4.0.0, wherever it is. PC SongCore and
our hook of the game's `GetVersion` do the same. Otherwise it is read as V2, which V3 maps also use.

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
  without custom data. Of duplicate difficulties, the first counts, which is also the one that is played.
- The custom data types are those in `v4`. The V2 structs only have the other names, and serde
  fills in the `v4` types from them.

The raw text stays in `Level::info_text`, so that mods can read their own custom data.

### Hash and ID

The hash is the uppercase SHA-1 of these files, one after the other:

- **V2:** the `Info.dat`, then each beatmap in the order listed.
- **V4:** the `Info.dat`, the audio data, then for each difficulty its beatmap and its lightshow.

Files that do not exist are skipped. The lightshow counts even if its beatmap is missing.

The ID is `custom_level_<hash>`, with ` WIP` after it for a WIP level. **Changing what is hashed
changes the ID of every level it affects.**

### Length

The length in seconds comes from the Ogg or WAV file. If the file does not say, the length is 0. The
code never guesses a length from the beatmaps.

## Giving levels to the game

There are two packs, "Custom Levels" and "Custom WIP Levels", each sorted by song name. The game
finds them in two repositories: ours has these and the packs that mods registered, and the game's has its
own packs and all of ours. Filling them takes an insert or two for each level, so a refresh does that in
the background:

1. In the background, `Packs::prepare` sorts the levels of our two packs and makes two new repositories.
   The game's own packs are those in its repository that are not in ours.
2. In the commit, `Packs::show` puts the contents of the new ones in the old ones. This only replaces
   references, so it is fast. The objects stay the same, so whoever has one sees the new packs, and the
   menu never reads one that is being filled.

When a mod registers or removes a pack, `update_packs` requests a refresh that covers no folder, and so only
does the above. `library_changed` then runs with nothing added or removed. The same happens if the game
loaded its packs again between 1 and 2.

These hooks answer the game from the library. They get the loader by injection:

| Hook | Behavior |
| --- | --- |
| `GetBeatmapLevelById`, `GetBeatmapLevel` | Fall back to the library if the game finds nothing. |
| `CheckBeatmapLevelDataExistsAsync` | Whether the library has the custom level. |
| `LoadBeatmapLevelDataAsync` | The level data, from the game's cache or the level. It is added to that cache, so the game can evict it. [Checks the level](#opened-levels). |
| `LoadAllBeatmapLevelPacks` | The game makes a repository without our packs. If the levels are loaded already, this requests a refresh of the packs. |
| `ReloadCustomLevelPackCollectionAsync` | Our repository, once the first refresh is done. Follows the game's cancellation token. |

### The song list

`NavigationControllerUpdater` updates the list on `library_changed`. The list keeps its scroll position
and selects, in this order:

1. The new version of the selected level, found by its path. Editing a level changes its hash, and so
   its ID.
2. The selected level.
3. The level that is now in its place, or the last one if the list is now shorter.

## Interface for mods

`shared/loading.h` and `shared/levels.h` are the public C ABI for this, and `shared/songcore.hpp` wraps
it for C++. It replaces the interface of the C++ version.

- **Mods get a library, not lookups in global state.** Several lookups in one library always agree,
  also while a refresh commits. There is none until the first refresh is done.
- **One event has what changed.** A mod that keeps something per level updates only that.
- **Callbacks tell when work is done,** and whether it was done, failed or was cancelled. They run once,
  on the main thread, after the commit.
- **Mods register packs.** They are shown until removed, also after a refresh or a soft restart.
- A `songcore_level` is an `Arc<CustomLevel>`. A level or library stays valid while it is held, also
  after a refresh.

The events belong to the `SongLoader`. It passes them on to `MOD_EVENTS` in `api.rs`, which has the
subscriptions of mods. That is a static, so mods can subscribe before the game starts, and their
subscriptions survive a soft restart.

Before the loader starts, there is no library, and deleting fails at once. A refresh waits: its `done` is
kept in a static, and the first refresh calls it. If the loader cannot be made, it fails.

## Known limits

- A normal level that was changed outside SongCore keeps its old details, hash and ID until it is opened
  or a mod names its folder. After a restart, its details are new, but its hash and length are not.
- What still assumes files on a disk is in [the target](song-loading-target.md#other-sources).

## Tests

`cargo test -p beatmap_models -p song_load_rs -p sha1_neon` covers this on a PC:

- Each row of the compare table, for each scope.
- Adding, changing, removing and breaking levels gives the same library as loading from nothing, with
  1 thread and with many.
- Cancelling, and merging scopes.
- The cache: a damaged file, another format, a failed save, and stamps that do not come from files.
- Level hashes.

Nothing in `songcore` or `cpp` has automated tests: the game objects, packs, events, timer, hooks and
song list need a headset.
