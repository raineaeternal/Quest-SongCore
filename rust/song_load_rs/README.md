# song_load_rs

Finds Beat Saber custom levels on disk, and reads, checks, hashes and keeps them. It does not need the
game, so it runs and is tested on a PC. `songcore` turns its levels into the game's objects.

There are two ways in:

| To | Use |
| --- | --- |
| Load folders full of levels, and keep them up to date | `LevelLoader` |
| Read one level | `BeatmapSource` and `Level::load` |

`LevelLoader::refresh` is async and needs a Tokio runtime. Everything else blocks, so call it from a blocking
thread, such as with `spawn_blocking`.

## Loading a library

`LevelLoader::refresh` compares the disk with the `Library` you have, loads only what changed, and
returns a new one. Start with an empty library.

```rust,no_run
use std::sync::Arc;

use song_load_rs::{Level, LevelLoader, Library, Root, Scope};

#[tokio::main]
async fn main() {
    // Remembers hashes and song lengths, so that the next start is faster.
    let cache_file = "LevelCache.json".into();
    // Where levels that the game cannot read in place are unpacked.
    let unpack_folder = "Unpacked".into();
    // How many levels to load at once.
    let threads = 4;
    let loader = LevelLoader::new(cache_file, unpack_folder, threads);

    let roots = vec![
        Root { path: "CustomLevels".into(), wip: false },
        Root { path: "CustomWIPLevels".into(), wip: true },
    ];
    let known: Arc<Library<Level>> = Arc::default();
    let refreshed = loader
        .refresh(
            known,
            &Scope::New,
            roots,
            // Makes what the library keeps for a level. Here, the level itself.
            |level| Ok(level),
            // Whether that is still right for a level whose files did not change.
            |_| true,
        )
        .await
        .expect("nobody called `cancel`");

    println!("{} added, {} removed", refreshed.added.len(), refreshed.removed.len());
    for level in refreshed.library.all() {
        println!("{}: {}", level.id, level.info.song_name);
    }
}
```

Pass `refreshed.library` as `known` the next time. A level that does not load is logged and left out,
and does not affect the others.

**Scopes.** A `Scope` says what to look at:

| Scope | Scans | Checks levels for changes |
| --- | --- | --- |
| `New` | Every root | Only WIP levels |
| `NewAnd` | Every root | WIP levels, and those in these folders |
| `Folders` | Only these folders | Yes |

A level that is not checked stays as it is, or loads with its cached hash and length after a restart.
`Level::is_unchanged` tells whether its files are still the same, for example when it is opened.

**Looking levels up.** A `Library` never changes, so everything you ask one library fits together. It
has `all`, `by_path`, `by_id` and `by_hash`.

**Keeping more than a `Level`.** The library can hold any type that implements `AsRef<Level>`, such as
one with the game's objects. Return it from the first closure. If the second closure returns `false`
for a level, it is made again without reading its files.

**While it runs.** `LevelLoader::progress` has the finished and total number of levels. The total can go
down, as folders without a level only drop out when they are listed.
`LevelLoader::cancel` stops this refresh and all later ones, and `refresh` then returns `None`.

**Several requests.** `RefreshQueue` decides what to run when refreshes are requested during another
one: they become a single refresh after it.

## Reading one level

A `BeatmapSource` reads files by the names in the level's `Info.dat`, from a folder or a zip.
`Level::load` checks that all files exist, and works out the ID, the hash and the song's length. With
`false` as the last argument, it takes these from the cache without looking at the files.

```rust,no_run
use song_load_rs::cache::Cache;
use song_load_rs::{BeatmapSource, FoundLevel, Level};

fn main() -> anyhow::Result<()> {
    let found = FoundLevel {
        path: "CustomLevels/My Song".into(),
        wip: false,
        // `None` for a zip.
        info: Some("Info.dat".into()),
    };
    let mut source = BeatmapSource::new(&found);
    // An empty cache, so the level is always hashed.
    let cache = Cache::default();
    let (level, _) = Level::load(&mut source, &found, &cache, "Unpacked".as_ref(), true)?;
    println!("{} by {}, {} s", level.info.song_name, level.info.song_author, level.duration);

    for map in &level.info.difficulties {
        let contents = source.read(&map.beatmap)?;
        println!("{} {:?}: {} bytes", map.characteristic, map.difficulty, contents.len());
    }
    Ok(())
}
```

Make a new `BeatmapSource` each time you look at a level: it remembers what it saw of each file.

The scan of `LevelLoader` does not find zips yet, because the game cannot read them.

## What is in it

| Item | What it is |
| --- | --- |
| `LevelLoader`, `Root`, `Scope`, `Refreshed` | Loading a library, and what changed |
| `Library` | The loaded levels |
| `RefreshQueue`, `Requested` | Which refresh runs next |
| `Level` | All that a level's files say |
| `LevelDetails`, `CharacteristicDetails` | The custom data in its `Info.dat` that SongCore reads |
| `BeatmapSource`, `BeatmapFile`, `FoundLevel` | The files of one level |
| `delete_level`, `hash_from_level_id`, `Color` | Helpers |
| `info` | The `Info.dat`, the same for every format |
| `cache` | The stamps, hashes and lengths of levels |
| `text` | UTF-16 text helpers for `songcore`'s hooks |

Level hashes must match PC SongCore. They are part of the level ID, which playlists and leaderboards
use.

[song-loading.md](../../docs/song-loading.md) specifies how all of this works. Test it with
`cargo test -p song_load_rs`.
