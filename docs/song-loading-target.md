# Song loading: target design

The song loading that we want to build. **Nothing here is implemented as described yet.**
[song-loading.md](song-loading.md) specifies the current code. When a [stage](#stages) is done,
move what it changes there.

"Must" is a requirement. Everything else explains how we expect to meet it.

## The idea

Every refresh is the same operation: compare the disk with the levels in memory, and apply the
difference.

```
 scan ──> compare ──> load ──> create ──> commit
 └────── song_load_rs ─────┘  └─── songcore ───┘
```

| Step | Input | Output |
| --- | --- | --- |
| Scan | Folders | Where levels are, and the names of their files |
| Compare | The scan and the current library | Which levels to keep, load and forget |
| Load | New and changed levels | A `Level` for each. No game objects. |
| Create | Each `Level` | A `CustomLevel`, with the game's objects |
| Commit | All of the above | A new library, new packs and the events, in one frame |

Starting the game, pressing refresh, downloading a level and deleting one differ only in which
folders they scan and which levels they compare.

## Requirements

1. The game must stay responsive. Only events, the commit and what needs Unity objects run on the
   main thread.
2. Level IDs must match PC SongCore.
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
| Cached level, after a restart | 1 | *n* + 1 | 1 |
| Level that is not cached | 1 | *n* + 1 | *n* + 1, each once |

Only symlinks, names in another case and files in subfolders may cost more. Tests must check these
numbers, so all file access goes through one module that can count it.

We have no time targets yet. Set them after measuring on a headset.

## Data

### Library

The library is immutable. A refresh makes a new one, and the commit replaces the old one.

```rust
pub struct Library<T> {
    /// Sorted by path, with those that are not WIP first.
    all: Vec<Arc<T>>,
    by_path: HashMap<PathBuf, Arc<T>>,
    /// By lowercase ID. Looking up a hash tries its WIP ID, then its normal one.
    by_id: HashMap<String, Arc<T>>,
}
```

`SongLoader` has an `RwLock<Arc<Library<CustomLevel>>>`, which is locked only to clone or replace
the `Arc`. Whoever asks several questions asks one library, so the answers fit together. The
lookups match as they do now.

These are plain standard maps on purpose. On a PC with 5,000 levels, a lookup takes about 0.15 µs
and making the whole library a few milliseconds, which is nothing next to the file requests. A
`HashMap` by `PathBuf` also treats `a/b/` and `a//b` as `a/b`, which comparing bytes would not.

**TODO:** Consider a sorted array with binary search instead of `by_path`. It would save the map and
its copy of every path. It is slower than a map unless paths are compared as bytes (about 1.1 µs
against 0.15 µs), and then it misses other spellings of the same path. So paths would first have to
be brought to one spelling, both when a level is loaded and when it is looked up.

### File stamps

A stamp tells whether a file changed. Each level keeps one for its `Info.dat` and one for each file
that it names:

```rust
pub struct FileStamp {
    /// Relative to the level, so files in subfolders count too.
    name: PathBuf,
    size: u64,
    modified: SystemTime,
}
```

A level is unchanged if the scan finds the same `Info.dat` name and every stamp still matches. This
replaces the fingerprint, which ignores subfolders and combines all files into 32 bits with XOR, so
that two changes can cancel out. Files that the `Info.dat` does not name no longer matter.

### Cache

The cache has the stamps, hash and length of each level by its path. An entry counts if its stamps
match, which can be checked before the `Info.dat` is read.

- It is a new file, `LevelCache.json`, with a version number and a format of its own.
- The C++ version's `CachedSongData.json` is neither read nor written. The first start after the
  update therefore hashes every level once.
- Reading does not check that paths exist. Saving keeps only levels in the library, and those in
  folders that could not be read.
- It is saved only if it changed. It is written to a temporary file that is then renamed, so a
  crash cannot damage it.
- A damaged file, or one of another version, is ignored and replaced.
- It does not change while levels load, so the threads read it without a lock. Each returns its new
  entry with its level, and the refresh puts them together at the end.

## Refreshing

### Requests

```rust
pub enum Scope {
    /// Every root. Known levels are not checked for changes, except WIP ones.
    New,
    /// Every root, and every level is checked for changes.
    Changed,
    /// Only these folders, and every level in them is checked for changes.
    Folders(BTreeSet<PathBuf>),
}
```

- Every scope forgets the levels that are gone from what it scans.
- WIP levels are always checked, because they are the ones that people edit. There are few of them.
- At the start of the game the library is empty, so `New` loads every level.

| Caller | Scope |
| --- | --- |
| The start of the game | `New` |
| The player, with the refresh button | `New` |
| A mod that downloaded or changed levels | `Folders` |
| A mod that does not know what changed | `New` or `Changed` |
| Deleting | `Folders`, with the deleted level |
| [Polling](#polling-wip-folders) | `Folders`, with the WIP folders that changed |

One refresh runs at a time. Requests that arrive meanwhile become one refresh after it, which
covers all of them. Each caller is told when the refresh that covers it has ended.

### Polling WIP folders

People edit WIP levels from outside the game, so nobody asks for a refresh. While the menu is open,
the WIP roots are therefore checked every 2 seconds, with a [scan](#scan) and a
[compare](#compare) in the background:

1. If nothing changed, nothing else happens. No events run, and the menu does not show loading.
2. If something changed, wait for the next check. An editor or a copy may still be writing.
3. If that check finds the same stamps, request a refresh of the changed folders.

- **Not while playing.** File access could drop frames. The menu's container owns the task, so it
  stops when the menu does and checks at once when the menu is back.
- **Not during a refresh.** The check is skipped until the next one.
- **Broken levels are remembered.** The loader keeps the stamps of levels that failed. Otherwise
  each check would find a broken level as new, and load it again. A level is tried again once a file
  in it changes, or in an explicit refresh.
- **The selection follows the path.** Editing a level changes its hash, and so its ID. The song list
  selects the new version of the level that was selected.

A check costs one listing for each folder and one lookup for each file that a level uses. That is
little for a few WIP levels, but somebody may have many. If a check takes longer than 200 ms, the
next one waits ten times as long as it took.

### Threads

Scanning, loading and creating run in parallel. How many threads do so depends on the CPU:

```rust
/// The game's main and render threads need a core each.
const RESERVED_CORES: usize = 2;

pub fn thread_count() -> usize {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    cores.saturating_sub(RESERVED_CORES).max(2)
}
```

`available_parallelism` counts only the cores that the game may use, which can be fewer than the
headset has. With 8 cores this gives 6 threads. There are at least 2, because a thread often waits
for a file.

The count is read at the start of each refresh, and one limit covers all of its parallel work. The
work runs on the blocking threads of the runtime that already exists, which lapiz attaches to
il2cpp.

The threads share only what does not change, and return their results. The one exception is the
progress, which is a single `AtomicU64` with both the levels done and the total, so that the two
always fit together.

### Scan

- The rules for what is a level stay the same.
- Folders are listed in parallel, within [one limit](#threads) for all roots together.
- The scan passes the file names on, so nothing lists the folder again.
- A folder that does not exist has no levels. One that cannot be read is reported as such, and its
  known levels are kept.

The scan ends before loading starts. Overlapping them would save little, because the scan is the
short part, and the progress bar needs the total.

### Compare

Compare is a function without file access other than looking up stamps. For each path it decides:

| On disk | In memory | Result |
| --- | --- | --- |
| Yes | No | Load |
| Yes | Yes, and unchanged or not checked | Keep the same `Arc` |
| Yes | Yes, but changed | Load |
| No | Yes | Forget |
| Unknown, because a folder cannot be read | Yes | Keep |

If only a characteristic was registered or removed that a kept level uses, the level is created
again from its `Level`, without reading files.

### Load

Levels load in parallel, each on one [thread](#threads):

1. Look up the stamps in the cache entry, and compare.
2. Read the `Info.dat` once. Hashing uses the same bytes.
3. Parse it, and check with the scan's names that every file exists.
4. Without a cache entry that counts, hash the files and read the length. Stamps are taken before
   reading, so a file that changes meanwhile does not match next time.

A changed level that no longer loads is forgotten, and the reason is logged.

### Create

`LevelFactory` makes the game's objects for each level right after it loaded, on the same thread. So
levels are created in parallel too, and the progress covers creating them. `song_load_rs` gets this
step as a function, and still knows nothing about the game.

This is safe for what follows the usual rules of C# and Unity:

- **Plain C# objects can be made on any attached thread.** That is all a level needs: strings,
  arrays, dictionaries, `BeatmapBasicData`, `ColorScheme`, the preview data and the level itself.
  Each belongs to one thread until the commit.
- **Unity objects are for the main thread**, such as sprites and `ScriptableObject`s. What levels
  need from them, such as the names of the environments, is read once on the main thread before
  loading starts, and shared read-only.
- **Shared C# collections are not changed in parallel.** Threads return their levels, and the
  commit adds them to the packs.

The level data is still made when the game first opens a level.

### Commit

Everything slow is prepared before this, off the main thread: the new library, the sorted arrays
for the packs, and what was added and removed. Then, in one frame on the main thread:

1. Put the arrays in the packs, and replace the library.
2. Publish the packs, with those that mods registered.
3. Run `library_changed`.

The old library is then dropped in the background, because freeing thousands of levels takes time.

If no level changed, there is no commit, except for the first refresh after the game starts. The
menu then keeps its list as it is.

Now the packs are changed in the background, while the menu may read them. That must not happen
any more.

### Cancelling

A soft restart cancels the refresh. No more levels start loading, those that are loading finish and
are dropped, and nothing is committed. What was hashed is still saved in the cache. Callers are told
that it was cancelled, so nobody waits forever.

## Deleting

Deleting is part of a refresh, so it cannot overlap with one. Now a level that is deleted while a
full refresh runs can come back.

1. `level_will_be_deleted` runs on the main thread.
2. The level's files are deleted in the background.
3. A refresh of the level's folder runs and commits. `library_changed` has the level in `removed`.

The packs lose the level at once. If some files could not be deleted, the refresh finds out what is
left. The delete button no longer starts a refresh of its own. The song list selects the next level
that still exists, and keeps its place.

## Interface for mods

The C ABI and `songcore.hpp` are replaced to fit this design. Mods that use song loading have to be
updated. This is the whole interface for it:

```c
// Held until released. Null until the first refresh is committed.
songcore_library const* songcore_library_current(void);
void songcore_library_release(songcore_library const* library);
// The levels are borrowed from the library.
void songcore_library_levels(songcore_library const* library, songcore_visit_levels visit, void* user);
songcore_level const* songcore_library_by_id(songcore_library const* library, SongCoreStr id);
songcore_level const* songcore_library_by_hash(songcore_library const* library, SongCoreStr hash);
songcore_level const* songcore_library_by_path(songcore_library const* library, SongCoreStr path);

// `done` may be null. It runs once, on the main thread, after the commit.
void songcore_refresh(songcore_scope scope, songcore_done done, void* user);
void songcore_refresh_folders(SongCoreStr const* paths, size_t count, songcore_done done, void* user);
void songcore_delete_level(songcore_level const* level, songcore_done done, void* user);

typedef struct {
    songcore_library const* library;
    songcore_level const* const* added;    // new, or loaded again
    size_t added_count;
    songcore_level const* const* removed;  // gone, or replaced by one in `added`
    size_t removed_count;
} songcore_library_change;

uint64_t songcore_on_refresh_started(void (*callback)(void* user), void* user);
uint64_t songcore_on_refresh_ended(songcore_done callback, void* user);
uint64_t songcore_on_library_changed(
    void (*callback)(void* user, songcore_library_change const* change), void* user);
uint64_t songcore_on_level_will_be_deleted(
    void (*callback)(void* user, songcore_level const* level), void* user);

// Shown until it is removed, also after a refresh.
void songcore_add_level_pack(songcore_beatmap_level_pack* pack);
void songcore_remove_level_pack(songcore_beatmap_level_pack* pack);
```

Each `on` function has an `off` function, as now. `songcore_done` gets whether the work was done,
failed or cancelled. Progress and the configured paths stay as they are.

- **Mods get a library, not lookups in global state.** Several lookups in one library always agree,
  also while a refresh commits.
- **One event has what changed.** It replaces `songs_loaded` and `song_deleted`. A mod that keeps
  something per level updates only that, and does not go through every level again.
- **Callbacks replace completions.** Waiting for a completion on the main thread was a deadlock,
  and polling one needed a frame update.
- **Mods register packs.** They no longer change our repository during an event, so the pack
  events and `songcore_refresh_level_packs` are not needed.
- **No loaded flag.** There is a library, or there is none yet.

## Zips

A zip is a level that is read without unpacking it:

- `BeatmapSource` already hides whether the files are in a folder or a zip. A zip has one stamp,
  its own.
- C++ custom types implement `IBeatmapLevelData` and `IPreviewMediaData`, and get the contents from
  Rust. Then the unpack folder is removed.

This does not depend on the rest, and stays off until it works on a headset.

## Structure

| Part | Crate | Knows about |
| --- | --- | --- |
| `disk` | `song_load_rs` | File access and the limit. The only module that uses `std::fs` for levels. |
| `scan` | `song_load_rs` | Which folders are levels |
| `level` | `song_load_rs` | Reading, hashing and timing one level |
| `cache` | `song_load_rs` | Stamps, hashes and lengths, and their file |
| `library` | `song_load_rs` | The immutable library and its lookups |
| `refresh` | `song_load_rs` | The scopes, the queue, comparing, the thread count and progress |
| `LevelFactory` | `songcore` | Creating the game's objects |
| `Packs` | `songcore` | Preparing and publishing the packs |
| `SongLoader` | `songcore` | Running the steps, the commit, the events and deleting |
| `api.rs` | `songcore_ui` | The interface for mods |

The state, Zenject services and hooks stay as [AGENTS.md](../AGENTS.md) describes.

## What we leave out

- **Showing levels from the cache before checking the disk.** The menu could list levels that are
  gone, and levels would change under the player.
- **Keeping parsed `Info.dat` files in the cache.** It saves one open per level, for a much bigger
  cache that has to follow every change to the parser.
- **Watching or polling normal folders.** A mod or the player starts the refresh. Only
  [WIP folders are polled](#polling-wip-folders).
- **Guessing song lengths.** An unknown length stays 0.
- **A faster hasher, such as `ahash` or `foldhash`.** With them, a lookup by ID took 160 and 157 ns
  instead of 148 ns, because hashing is not the slow part. The standard one needs no dependency.
- **Hashes as 20 bytes instead of text.** It saves nothing for custom levels, and needs a parser.
- **A container like `std::hive`, or a slot map.** They keep addresses stable while items are added
  and removed. The library never changes, and an `Arc` already keeps its level in place.
- **Concurrent maps, such as `DashMap`.** No map is written by several threads. Returning results is
  simpler, and gives the same outcome in any order.
- **`arc-swap` for the library.** It would avoid a lock that is only held to clone or replace a
  pointer. Consider it only if a profile shows waiting there.
- **`rayon`.** It would work: its `start_handler` can attach the threads to il2cpp, and a pool of a
  fixed size would be the one limit. But it is best at splitting CPU work into small pieces, and
  here each level is one big piece that mostly waits for files. It would add a second pool next to
  Tokio's, which we need anyway. Consider it if a headset shows that parsing, hashing or creating
  takes most of the time.
- **A set for the file names of a level.** A level has about ten, and searching a `Vec` of nine took
  6 ns per name instead of 18 ns.

## Tests

On a PC:

- The file requests above, for each case.
- Each row of the compare table, and each scope.
- Adding, changing, removing and breaking a level gives the same library as loading from nothing.
- Loading with 1 thread and with many gives the same library.
- Polling: no change, a file that is still being written, a level that stays broken, and one that is
  fixed.
- Requests during a refresh, deleting during a refresh, and cancelling at every step.
- The cache: a damaged file, one of another version, and an interrupted save.
- Level hashes, against values from PC SongCore.

On a headset, with a large library: the time of each step, the longest frame during a refresh, and
the hooks, events and song list.

## Stages

Each stage works by itself, and the tests pass after it.

| Stage | Adds | Depends on |
| --- | --- | --- |
| 1 | `disk`, the thread count, the parallel scan, and one listing per level. Optimizations 1 to 5 in [song-loading.md](song-loading.md#planned-optimizations). | |
| 2 | File stamps and the new cache | 1 |
| 3 | The immutable library, comparing, the scopes, and creating in parallel | 2 |
| 4 | The commit in one frame, and the new interface for mods | 3 |
| 5 | Deleting through the queue, and keeping the place in the song list | 4 |
| 6 | Polling WIP folders | 5 |
| 7 | Zips without unpacking | 1 |

Stage 1 has a prototype. In it, a normal start took 0.26 s instead of 3.5 s for 500 levels, with a
simulated delay on each file request. Measure stage 1 on a headset before the later stages, because
that shows where the time really goes.

## To decide

1. **How often to poll.** 2 seconds is a guess. Measure what a check costs on a headset.
2. **More threads for scanning.** Scanning mostly waits for files, so more threads than cores may
   help. Measure on a headset whether it needs a limit of its own.
