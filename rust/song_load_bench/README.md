# Song loading benchmark

Compares how fast three versions of SongCore's Rust song loading refresh the levels:

| Version | Commit | What it is |
| --- | --- | --- |
| original | `33f3937` | The Rust port before the async rewrite. Searches folders on one thread, and loads levels on 8 |
| Raine | `e998c53` | `dev/rust-interop-fern-rebased`. The original, with a parallel search and one listing per level |
| async | The working tree | `dev/rust-lapiz-async`. A rewrite on Tokio, which compares each file with what is known |

Measured on 2026-12-25, after the [changes to async](#what-made-async-fast). Since then, async no longer
looks up the files of cached levels that are not WIP, so its time for a later start is not up to date.
The [file requests](#file-requests) are.

## Summary

- **On a FUSE mount, as `/sdcard` is on a headset, async is the fastest in every scenario.** A normal start
  takes 55% less time than Raine's, and looking for an edited level 44% less.
- **With files in memory, async is as fast as Raine's or faster.**
- **Both are far ahead of the original**, up to 26 times as fast when there is nothing new.

None of this ran on a headset. See [Limits](#limits).

## Results

Mean time of a refresh in milliseconds, with 8 threads. The best is bold, or both if they are within 3%.

### On a FUSE mount

100 levels on a hard disk with NTFS, which Linux mounts through FUSE. The contents of the files were
mostly in memory, so this shows the cost of FUSE and not of the disk.

| Scenario | Original | Raine | Async |
| --- | ---: | ---: | ---: |
| First start, nothing cached | 413 | 122 | **96** |
| Later start, hashes cached | 308 | 43.9 | **19.6** |
| Refresh, nothing new | 185 | 8.5 | **7.1** |
| Refresh, one new level | 196 | 15.1 | **9.9** |
| Refresh, one edited level | 300 | 31.7 | **17.8** |
| Refresh one folder | cannot | 7.7 | **6.8** |

### Files in memory

500 levels on an SSD with ext4, all in the page cache. This mostly shows each version's own overhead.

| Scenario | Original | Raine | Async |
| --- | ---: | ---: | ---: |
| First start, nothing cached | 312 | **307** | **306** |
| Later start, hashes cached | 28.1 | 13.2 | **11.0** |
| Refresh, nothing new | 16.0 | 3.2 | **2.9** |
| Refresh, one new level | 22.4 | 8.2 | **8.0** |
| Refresh, one edited level | 31.6 | 13.8 | **8.6** |
| Refresh one folder | cannot | 6.3 | **5.8** |

The original was measured some minutes before the other two. Most 95% confidence intervals are within 4%
of the mean. The exceptions are "one new level" for async on FUSE (9.0 to 11.1 ms), and for the original in
memory, with "one edited level" (up to 9%).

### File requests

System calls on the levels' files, for 100 levels. Unlike the times, these do not depend on the
computer.

| Scenario | Original | Raine | Async |
| --- | ---: | ---: | ---: |
| First start | 10904 | 6204 | **5406** |
| Later start | 6105 | 2105 | **706** |
| Nothing new | 1704 | 404 | **306** |
| One new level | 1796 | 462 | **357** |
| One edited level | 6053 | 2046 | **1149** |
| One folder | cannot | 63 | **54** |

## What made async fast

The first version of this report, for commit `f569d0f`, had async behind Raine's in every scenario with
files in memory: 445 ms for a first start, 33 for a later one and 7.4 with nothing new. Since then:

1. **Files are looked up in the open folder**, instead of by their full path. FUSE may look up every folder of
   a path again for each request. On the FUSE mount, this halved a later start.
2. **A folder is one job on one thread**, from listing it to creating its level, in plain blocking code.
   `tokio::fs` moved to another thread and back for each request, about 20 times for a level.
3. **Each thread takes the next folder itself**, so none waits to be woken or is idle at the end.
4. **Saving the cache no longer waits for the disk** (`fsync`, 1 to 7 ms), and the new library is made
   meanwhile. After a power loss the levels may have to be hashed again.
5. **The library is sorted only once.**
6. **The mod always uses 8 threads**, as the other versions do. It used the number of cores less 2.

Asking the system to read the maps ahead (`posix_fadvise`) was tried too. It was not faster on any disk, and
made a first start on FUSE 7 to 10% slower.

## What is measured

| Scenario | Original | Raine | Async |
| --- | --- | --- | --- |
| Starts, nothing new, one new level | `full = false` | `Search::New` | `Scope::New` |
| One edited level | `full = true` | `Search::All` | `Scope::Folders` with the roots |
| One folder | - | `Scope::only_folders` | `Scope::Folders` |

For an edited level, the sync versions load every level again, with cached hashes. Async only compares the
files and loads what changed.

Each level has 1.5 MB of maps, a 4 MB song and V2 `Info.dat`. The test `same_levels` checks that all
versions load them with the same IDs and lengths.

## Limits

- **It ran on a PC**: a Ryzen 7 3700X on Linux, with other programs open. A headset has fewer and slower
  cores, and a different disk.
- **Nothing of the game is included**: no level objects, level packs, events or C++. The sync versions
  also have the game parse each `Info.dat`. Here all versions use the serde parser of async, which
  flatters the sync ones by an unknown amount.
- **The sync refreshes are copies.** Theirs were in `songcore`, next to the game, so `src/sync.rs` repeats
  them without the game. What they call in `song_load_rs` is the original code.
- **Hashing is slower here.** `sha1_neon` uses the CPU's SHA-1 instructions only on ARM, so first starts
  spend more of their time hashing than on a headset.
- **The FUSE mount is not Android's.** It is NTFS-3G on a PC. Stock Android
  caches names in `/sdcard/ModData`, so looking files up in the open folder probably gains less there.
- **Only V2 levels in folders** were tested, no V4 levels and no zips.

## Running it

```sh
cargo test --release                # do all versions load the same?
cargo bench                         # 1 to 2 minutes, charts in target/criterion

# On another disk, such as a FUSE mount
mkdir -p /path/on/the/disk
BENCH_LABEL=fuse BENCH_LEVELS=100 TMPDIR=/path/on/the/disk cargo bench

# File requests, needs strace
cargo build --release && python3 requests.py target/release/requests
```

This crate is a workspace of its own, so the old versions do not get into the mod's `Cargo.lock`. Cargo
fetches them from GitHub by commit. The async version is the one in the working tree.
