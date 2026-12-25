# Song loading: target design

What is still to come for song loading, and why the design is as it is.
[song-loading.md](song-loading.md) specifies the current code. When something here is done, move it
there.

## Stages

| Stage | Adds | State |
| --- | --- | --- |
| 1 | The parallel scan, and one listing per level | Done |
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

Levels may later come from memory or a server, with no files until they are unpacked. `BeatmapSource` is the
place for this: it makes its own [stamps](song-loading.md#stamps), and nothing else in loading, comparing or
the cache touches a level's files. `Version` gets a variant for each new way to tell versions apart, such as
a content hash or a server's version tag.

A source may block its thread for the disk, but not for a server. What comes from a server is downloaded before
its job starts, see [Network: a hybrid](#network-a-hybrid).

This still assumes a disk, and stays so until there is a second real source:

- **Scanning.** Only folders in the roots are searched, and `Scope::Folders` has paths.
- **A `PathBuf` is what identifies a level**, in the library, the scan and the C ABI. Only the cache's key
  is text.
- **The game reads from `Level::folder`.** So a zip is unpacked when it is loaded. With the custom types
  for [zips](#zips), the game would ask the source instead.
- **Deleting** removes the files at the level's path.
- **One refresh runs at a time.**

The level ID needs the hash of the map files, so a level cannot be listed before those are downloaded. The code
has a `TODO` at the main places that this touches.

Do not add a trait for sources or for scanning before there is a second real source.

## To measure on a headset

With a large library: the time of each step, the longest frame during a refresh, and the hooks, events
and song list. Then decide:

1. **How often to refresh WIP levels.** 5 seconds is a guess. It costs one listing for each folder and
   one lookup for each file that a level uses.
2. **How many threads.** 8 is what the first Rust port used. Check that it does not drop frames, above
   all while a first start hashes every level.
3. **Time targets.** There are none yet.
4. **What FUSE costs there.** Time one lookup by full path and one in the open folder, right after listing it and
   later. This shows whether names and details are cached.

## Async and blocking

A refresh is async only at the top. Listing, looking up, reading and hashing block a thread. That looks wrong for
work that mostly waits, so this is why.

### What async needs

Async is cheaper than threads when a task can wait **without** one: it registers with the system, gives its
thread to other tasks, and is woken when there is data. Sockets can do that. Files on Linux cannot. `epoll` does
not support regular files, so nothing can wake the task.

An async file API therefore needs a thread that blocks somewhere. The three models differ in where:

| Model | Who blocks | Costs for each request |
| --- | --- | --- |
| **One blocking job per folder** (ours) | One of our 8 threads, for the whole folder | The request |
| `tokio::fs` | A thread of Tokio's blocking pool, for one request | The request, a queue, and waking a thread twice |
| `io_uring` | Often a thread in the kernel | The request and a queue. Many can be sent at once |

`tokio::fs` [says so itself](https://docs.rs/tokio/latest/tokio/fs/index.html): it uses `spawn_blocking`, and
recommends as few of those calls as possible. A job for a whole folder is that advice taken to its end.

### Android

- **`io_uring` is blocked for apps** by the seccomp filter, [says Google](https://openwall.com/lists/oss-security/2023/07/19/7).
  Do not probe for it: a blocked system call normally kills the app with `SIGSYS`, not with an error to fall back
  from.
- **`/sdcard` is a FUSE mount.** The kernel passes what it has not cached to a daemon, Android's MediaProvider. Its
  own threads block on the real files. So even a perfectly async client waits for blocking threads, only in another
  process.
- **What the kernel caches decides the cost.** In [Android's source](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/refs/heads/main/jni/FuseDaemon.cpp)
  (`main`, read on 2026-12-25):

  | | Usual folders, such as `/sdcard/ModData` | `Android/data` and `Android/obb` |
  | --- | --- | --- |
  | Names | Cached without a limit | Not cached, so each folder of a path is asked for again |
  | Details | Cached without a limit | The same |

  A listing also always returns the details of the files, so looking them up right after it should be free. In
  `Android/data` and `Android/obb`, newer versions can skip the daemon instead (FUSE BPF). Our levels are in
  `/sdcard/ModData`. Meta may have changed any of this, so it has to be measured.
- **Opening a file still reaches the daemon each time.** Reading can skip it on devices with
  [FUSE passthrough](https://source.android.com/docs/core/storage/fuse-passthrough), from Android 12 on.
- **Threads that touch the game must be attached to il2cpp.** Lapiz attaches those of our Tokio runtime. Creating a
  level is part of its job, so the job has to run there anyway. Threads or callbacks from another I/O library would not
  be attached.
- **The main thread has about 8 to 14 ms for a frame** (120 to 72 Hz). It must never block, so the top of a refresh is
  async: the main thread awaits it, and a soft restart can cancel it.
- **Threads compete with the game for few cores.** Ones that wait cost nearly nothing, but 8 that hash may drop
  frames. That is a matter of their number and priority, not of async.

### If files were really async

Suppose Android allowed `io_uring`. One thread could then have hundreds of requests open, and send several with one
system call. For us little would change:

- **We need few at once.** Async wins with thousands of waiting tasks. 8 threads cost 8 stacks.
- **The requests of a level depend on each other.** List the folder, read the `Info.dat`, look up the files that it
  names, then read those. Only within the last two steps can requests be sent together.
- **The kernel still uses threads.** `io_uring` always gives a
  [`statx`](https://github.com/torvalds/linux/blob/master/io_uring/statx.c) to a worker thread, and has no request for
  listing a folder. On FUSE, the daemon's threads come after that.
- **Hashing needs a thread anyway**, and is most of a first start with fast files.
- **The code gets harder.** Buffers must live until the kernel is done with them, also when a task is cancelled, and
  every function that reads a file becomes async.

It could help a first start from a slow disk, where more open requests keep the disk busier. Reconsider if all
of these are true:

1. Apps may use `io_uring` on the headsets we support.
2. A trace on a headset shows the threads waiting for files for most of a refresh.
3. More threads do not fix that.

Only `BeatmapSource` and `scan` would change. The async top stays.

## Network: a hybrid

Nothing here is built, and it should not be before there is a real remote source.

For a server, async is right. Sockets can wake a task, a request takes 10 to 1000 times as long as one to the disk,
and a server can stop answering at all. As an example, take 500 levels with 10 requests each, one after the other,
that take 100 ms:

| | Levels at once | Time, if bandwidth is no limit |
| --- | --- | --- |
| 8 blocking threads | 8 | 63 s, and no local level loads meanwhile |
| Async | 64 | 8 s, on one or two threads |

So each kind of waiting gets the model that suits it:

| Waits for | Model |
| --- | --- |
| A server | Async tasks, with a limit, timeouts and retries |
| The disk | A blocking job for all requests that belong together |
| The CPU, such as hashing | The same blocking job |
| The main thread | `.await` on lapiz's `UnityExecutor` |

**The rule: async tasks do not touch files, and blocking jobs do not wait for a server.** The two meet only where a
finished download is handed over.

```
 async, many at once                        blocking, one job per level
 ┌──────────────────────────────┐ whole    ┌─────────────────────────┐ Scope::   ┌────────────┐
 │ list the server ─> compare   │ level    │ write to a temporary    │ Folders   │ the normal │
 │ version tags ─> download new ├─────────>│ folder, then rename it  ├──────────>│ refresh    │
 │ and changed levels           │ (bounded)│ into a local root       │           │            │
 └──────────────────────────────┘          └─────────────────────────┘           └────────────┘
```

- **Loading does not change.** It sees a folder in a local root. Hashing, the cache and the game need real files anyway.
- **A slow server holds up nothing.** Downloads run outside `LevelLoader`, which allows only one refresh at a time.
- **Limit both sides**: requests with `buffer_unordered`, and finished levels that wait to be written with a bounded
  channel. Otherwise a fast server fills the memory with songs.
- **A lost connection changes nothing.** Only an answer from the server may remove a level. An error must never look like
  an empty folder, or the library would forget all levels in it.
- **Cancelling** drops the async tasks at their next `.await`. A blocking job finishes. The temporary folder is on the same
  volume, so that renaming works, but outside the roots, and is emptied at the next start.
- **It has its own progress**, as a download may take minutes and a refresh does not.
- **The runtime is ready for it.** Lapiz builds it with `enable_all`, so it only needs Tokio's `net` feature and a client.

If levels should not be stored, download the files first and give the job a `BeatmapSource` that has them in memory. The
rule stays the same. Do not call an async client with `Handle::block_on` in a source: that is the first row of the
example.

## Performance findings

[The benchmark](../rust/song_load_bench/README.md) compares this branch with the first Rust port and with Raine's
branch. All of this is from a PC. "In memory" is 500 levels in the page cache. "On FUSE" is an NTFS disk that Linux mounts
through FUSE, with 100 levels unless it says otherwise.

| Finding | Measured | Decision |
| --- | --- | --- |
| Changing the thread costs more than most file requests. | In memory, a later start took 33 ms with `tokio::fs`, and 13 ms with each level on one thread. Raine's took 13 to 14 ms. | Blocking jobs with `std::fs`. |
| Waking a thread for each small job costs as much. | "Nothing new" took 5.9 ms with one `spawn_blocking` per folder, and 3.4 ms with batches. | No `buffer_unordered` over small jobs. |
| Batches leave threads idle at the end. | A first start was 9% slower than Raine's. | `run_all`: each thread takes the next folder itself. |
| More threads help if requests are slow. | With 0.2 ms more for each request, a later start took 325 ms with 4 threads and 167 ms with 8. | 8 threads, until a headset shows dropped frames. |
| Full paths are slow if FUSE does not cache names. | On FUSE with 40 levels, a later start took 22 ms, and 10 ms with files looked up in the open folder. In memory there was no difference. | The scan hands the open folder to `BeatmapSource`. |
| Loading while still scanning is not faster by itself. | On FUSE with 40 levels, a first start took 69.5 ms, and 69.8 ms with the scan first. | Kept, because one job per folder is simpler and keeps the folder open. |
| Small work for each folder adds up. | Hashing each path, looking up its root twice and merging unchanged levels made "nothing new" take 3.8 ms instead of 2.9 ms. | An unchanged level returns nothing. Only starting folders are checked for duplicates. |
| Reading maps ahead does not help. | With `posix_fadvise`, a first start on FUSE was 7 to 10% slower, and not faster on an SSD. | Left out. |
| Waiting for the disk is slow. | `fsync` took 1 to 7 ms for each save of the cache, more than all else in a small refresh. | Only write and rename. A power loss may cost the cache. |
| A simulated delay can mislead. | With the same delay for every request, this branch led Raine's. On real FUSE it was 10% behind for a first start, until files were looked up in the open folder. | Measure on a real FUSE mount, and best on a headset. |

Together, in ms:

| | In memory: Raine | In memory: ours | On FUSE: Raine | On FUSE: ours |
| --- | ---: | ---: | ---: | ---: |
| First start | 307 | 306 | 122 | 96 |
| Later start | 13.2 | 11.0 | 43.9 | 19.6 |
| Nothing new | 3.2 | 2.9 | 8.5 | 7.1 |

**Expect less from the open folder on a headset.** The test mount seems to ask again for each folder of a path. Android
caches names in `/sdcard/ModData`, as [described above](#android). The other findings do not depend on that.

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
- **`io_uring`, and async files in general.** See [Async and blocking](#async-and-blocking).
- **`rayon`.** It fits: each level is one blocking job, and `parallel.rs` does for them what a parallel
  iterator would. But there is little to gain. "Nothing new" is nearly all small jobs, and is already as
  fast as in Raine's version. A first start mostly hashes, which `rayon` cannot split, because SHA-1 goes
  through a level's files in order. It would replace about 15 lines, and add a
  second pool next to Tokio's, whose threads we would have to attach to il2cpp and stop on a soft restart
  ourselves. This is reasoning, nobody measured it. Consider it if the work inside a level can be split.
- **A set for the file names of a level.** A level has about ten, and searching a `Vec` of nine took
  6 ns per name instead of 18 ns.
