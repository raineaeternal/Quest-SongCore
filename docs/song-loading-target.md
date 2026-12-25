# Song loading: target design

What is still to come for song loading, and why the design is as it is.
[song-loading.md](song-loading.md) specifies the current code. When something here is done, move it
there.

## Stages

| Stage | Adds | State |
| --- | --- | --- |
| 1 | The thread count, the parallel scan, and one listing per level | Done |
| 2 | Stamps and the new cache | Done |
| 3 | The immutable library, comparing, the scopes, and creating in parallel | Done |
| 4 | The commit in one frame, and the new interface for mods | Done |
| 5 | Deleting through the queue, and keeping the place in the song list | Done |
| 6 | Refreshing the WIP folders with a timer | Done |
| 7 | [Zips without unpacking](#zips) | To do |

"Done" means that it builds for the Quest, and that its part in `song_load_rs` passes its tests. **None
of it has run on a headset.**

## Zips

A zip is a level that is read without unpacking it. `BeatmapSource` already reads one, but the game
cannot, so the scan ignores zips (`FIND_ZIPS`).

- C++ custom types must implement `IBeatmapLevelData` and `IPreviewMediaData`, and get the contents from
  Rust. Then the unpack folder is removed.
- This stays off until it works on a headset.

## Other sources

Levels may later come from memory or a server, with no files until they are unpacked. A `BeatmapSource`
is ready for this: it is async, it makes its own [stamps](song-loading.md#stamps), and nothing else in
loading, comparing or the cache touches a level's files. `Version` gets a variant for each new way to
tell versions apart, such as a content hash or a server's version tag.

This still assumes a disk, and stays so until there is a second real source:

- **Scanning.** Only folders in the roots are searched, and `Scope::Folders` has paths.
- **A `PathBuf` is what identifies a level**, in the library, the scan and the C ABI. Only the cache's key
  is text.
- **The game reads from `Level::folder`.** So a zip is unpacked when it is loaded. With the custom types
  for [zips](#zips), the game would ask the source instead.
- **Deleting** removes the files at the level's path.
- **One refresh runs at a time**, so a slow server would hold up the local levels.

A remote root, such as FTP, must report a lost connection as a folder that could not be listed. An empty
folder would make the library forget all of its levels. The level ID needs the hash of the map files, so
a level cannot be listed before those are downloaded. For now, download the levels to a local folder,
make that a root, and refresh what arrived with `Scope::Folders`. The code has a `TODO` at the
main places that this touches.

Do not add a trait for sources or for scanning before there is a second real source.

## To measure on a headset

With a large library: the time of each step, the longest frame during a refresh, and the hooks, events
and song list. Then decide:

1. **How often to refresh WIP levels.** 5 seconds is a guess. It costs one listing for each folder and
   one lookup for each file that a level uses.
2. **How many threads.** Scanning mostly waits for files, so more threads than cores may help.
3. **Time targets.** There are none yet.

On a PC with 500 levels of 9 files, 6 threads and a simulated delay of 0.3 ms on each file request:

| Refresh | Time | Lists | Lookups | Opens |
| --- | --- | --- | --- | --- |
| First start, without a cache | 0.84 s | 502 | 4000 | 3500 |
| Normal start | 0.32 s | 502 | 4000 | 500 |
| `Changed`, nothing changed | 0.29 s | 502 | 4000 | 0 |
| `New`, nothing new | 0.05 s | 502 | 160 | 0 |

The delay is a guess, so do not expect these times on a headset.

## Data structures

The library has plain standard maps on purpose. On a PC with 5,000 levels, a lookup takes about 0.15 µs
and making the whole library a few milliseconds, which is nothing next to the file requests. A
`HashMap` by `PathBuf` also treats `a/b/` and `a//b` as `a/b`, which comparing bytes would not.

**TODO:** Consider a sorted array with binary search instead of `by_path`. It would save the map and
its copy of every path. It is slower than a map unless paths are compared as bytes (about 1.1 µs
against 0.15 µs), and then it misses other spellings of the same path. So paths would first have to
be brought to one spelling, both when a level is loaded and when it is looked up.

## What we leave out

- **Showing levels from the cache before checking the disk.** The menu could list levels that are
  gone, and levels would change under the player.
- **Keeping parsed `Info.dat` files in the cache.** It saves one open per level, for a much bigger
  cache that has to follow every change to the parser.
- **Watching or polling normal folders.** A mod or the player starts the refresh. Only
  [WIP folders are refreshed by a timer](song-loading.md#wip-levels).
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
