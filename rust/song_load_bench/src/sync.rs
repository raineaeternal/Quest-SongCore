//! The refreshes of both sync versions. Those were in `songcore`, next to the game, so
//! this repeats `songs/refresh.rs` and `loader.rs` of their commits without the game's
//! objects, events and bridge calls. What they call in `song_load_rs` is the original code.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{iter, thread};

type Levels = BTreeMap<PathBuf, bool>;

/// `load_all`, later `create_levels`.
fn load_all<T: Send>(
    paths: Levels,
    threads: usize,
    load: impl Fn(PathBuf, bool) -> Option<T> + Sync,
) -> Vec<T> {
    let threads = paths.len().min(threads);
    let queue = Mutex::new(paths.into_iter());
    let work = || {
        iter::from_fn(|| queue.lock().unwrap().next())
            .filter_map(|(path, wip)| load(path, wip))
            .collect::<Vec<_>>()
    };
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    })
}

/// What did not change between the two versions: loading a level, and the state.
macro_rules! shared {
    ($name:ident, $krate:ident, $checks_maps_again:expr) => {
        use std::path::{Path, PathBuf};
        use std::sync::{Arc, RwLock};

        use anyhow::{Context, Result, bail};
        use $krate::beatmap::BeatmapSource;
        use $krate::cache::{FileCache, SongCache};
        use $krate::details::{self, LevelDetails, SaveDataVersion};
        use $krate::hash::DifficultyFiles;
        use $krate::level::LevelFiles;
        use $krate::library::{Level, Library};

        use super::{Levels, load_all};
        use crate::fixture::Fixture;
        use crate::loader::{Loader, Summary, parse};

        /// What was kept of a level, besides the game's object. Not read here.
        #[allow(dead_code)]
        pub struct Loaded {
            pub info: Arc<str>,
            pub details: Option<LevelDetails>,
            pub duration: f32,
        }

        pub struct $name {
            cache: RwLock<FileCache>,
            library: RwLock<Library<Arc<Loaded>>>,
            roots: Vec<(PathBuf, bool)>,
            unpack_folder: PathBuf,
            threads: usize,
        }

        impl $name {
            fn new(fixture: &Fixture, threads: usize) -> Self {
                let mut cache = FileCache::new(fixture.cache_file());
                // It is missing on the first start.
                let _ = cache.reload_cache();
                $name {
                    cache: RwLock::new(cache),
                    library: RwLock::default(),
                    roots: fixture.roots().into(),
                    unpack_folder: fixture.path("unpacked"),
                    threads,
                }
            }

            fn load(&self, path: &Path, wip: bool) -> Result<Level<Arc<Loaded>>> {
                let source = BeatmapSource::from_path(path)?;
                let name = source.get_info_dat_name().context("no info.dat")?;
                let folder = source.unpack(&self.unpack_folder)?;
                let info = source.get_file_text(name)?;
                assert!(!LevelFiles::is_v4(&info), "the fixture has no V4 levels");
                let details = serde_json::from_str(&info)
                    .ok()
                    .and_then(|info| details::parse(&info, SaveDataVersion::V3));

                let parsed = parse(&info)?;
                let maps = parsed.difficulty_beatmap_sets.iter();
                let maps = maps.flat_map(|set| &set.difficulty_beatmaps);
                let files = LevelFiles {
                    source: &source,
                    song: Path::new(&parsed.song_filename),
                    cover: Path::new(&parsed.cover_image_filename),
                    audio_data: None,
                    difficulties: maps
                        .map(|map| DifficultyFiles {
                            beatmap: Path::new(&map.beatmap_filename),
                            lightshow: Path::new(""),
                        })
                        .collect(),
                };
                if let Some(file) = files.missing_file() {
                    bail!("missing level file '{}'", file.display());
                }
                let hash = files.hash(&self.cache, |_| {}).context("could not hash the level")?;
                let duration = files.length(&self.cache).context("no length")?;
                if $checks_maps_again {
                    for map in &files.difficulties {
                        anyhow::ensure!(folder.join(map.beatmap).is_file());
                    }
                }
                let suffix = if wip { " WIP" } else { "" };
                Ok(Level {
                    id: format!("custom_level_{hash}{suffix}"),
                    folder,
                    wip,
                    object: Arc::new(Loaded { info: Arc::from(info), details, duration }),
                })
            }

            fn load_all(&self, paths: Levels) -> Vec<(PathBuf, Level<Arc<Loaded>>)> {
                load_all(paths, self.threads, |path, wip| {
                    let level = self.load(&path, wip).unwrap();
                    Some((path, level))
                })
            }

            fn summary(&self) -> Summary {
                let library = self.library.read().unwrap();
                let levels = library.iter();
                levels
                    .map(|(path, level)| {
                        (path.to_owned(), (level.id.clone(), level.object.duration))
                    })
                    .collect()
            }
        }
    };
}

pub mod original {
    use song_load_original::library::find_levels;

    // It looked for each map once more when it made the game's object.
    shared!(Original, song_load_original, true);

    impl Original {
        fn refresh_now(&self, full: bool) {
            let mut paths = Levels::new();
            for (root, wip) in &self.roots {
                for path in find_levels(root, &mut |_, _| {}).unwrap() {
                    paths.entry(path).or_insert(*wip);
                }
            }
            if !full {
                let library = self.library.read().unwrap();
                paths.retain(|path, _| !library.contains(path));
            }
            let loaded = self.load_all(paths);
            {
                let mut library = self.library.write().unwrap();
                if full {
                    *library = loaded.into_iter().collect();
                } else {
                    library.extend(loaded);
                }
            }
            self.cache.read().unwrap().save_cache().unwrap();
        }
    }

    impl Loader for Original {
        fn start(fixture: &Fixture, threads: usize) -> Self {
            Self::new(fixture, threads)
        }

        fn refresh_new(&mut self) {
            self.refresh_now(false);
        }

        fn refresh_changed(&mut self) {
            self.refresh_now(true);
        }

        fn refresh_folder(&mut self, _: &Path) -> bool {
            false
        }

        fn forget(&mut self, level: &Path) {
            self.library.write().unwrap().remove(level);
        }

        fn summary(&self) -> Summary {
            self.summary()
        }
    }
}

pub mod raine {
    use std::collections::BTreeSet;

    use song_load_raine::library::{
        read_level_paths_in_folder, read_level_paths_in_root, resolve_in_roots,
    };
    use song_load_raine::refresh::{Scope, Search};

    shared!(Raine, song_load_raine, false);

    impl Raine {
        fn update_levels_in_scope(&self, scope: &Scope) {
            let mut found = Levels::new();
            if scope.search != Search::Nothing {
                for (root, wip) in &self.roots {
                    self.read_level_paths(root, *wip, &mut found);
                }
            }
            let mut requested_folders = BTreeSet::new();
            for path in &scope.paths {
                let (folder, wip) = resolve_in_roots(&self.roots, path).unwrap();
                if scope.search == Search::Nothing {
                    self.read_level_paths(&folder, wip, &mut found);
                }
                requested_folders.insert(folder);
            }

            let is_outdated = |path: &Path| {
                scope.search == Search::All
                    || path.ancestors().any(|folder| requested_folders.contains(folder))
            };
            let mut paths = found.clone();
            {
                let library = self.library.read().unwrap();
                paths.retain(|path, _| is_outdated(path) || !library.contains(path));
            }
            let loaded = self.load_all(paths);
            self.library.write().unwrap().update_levels(is_outdated, loaded);
            let is_known = |path: &Path| {
                found.contains_key(path)
                    || scope.search == Search::Nothing
                        && self.library.read().unwrap().contains(path)
            };
            self.cache.read().unwrap().save_cache(&is_known).unwrap();
        }

        fn read_level_paths(&self, folder: &Path, wip: bool, levels: &mut Levels) {
            let found = if self.roots.iter().any(|(root, _)| root == folder) {
                read_level_paths_in_root(folder, &mut |_, _| {})
            } else {
                read_level_paths_in_folder(folder, &mut |_, _| {})
            };
            for path in found.unwrap() {
                levels.entry(path).or_insert(wip);
            }
        }
    }

    impl Loader for Raine {
        fn start(fixture: &Fixture, threads: usize) -> Self {
            Self::new(fixture, threads)
        }

        fn refresh_new(&mut self) {
            self.update_levels_in_scope(&Scope::every_folder(Search::New));
        }

        fn refresh_changed(&mut self) {
            self.update_levels_in_scope(&Scope::every_folder(Search::All));
        }

        fn refresh_folder(&mut self, folder: &Path) -> bool {
            self.update_levels_in_scope(&Scope::only_folders([folder.to_owned()]));
            true
        }

        fn forget(&mut self, level: &Path) {
            self.library.write().unwrap().delete(level);
        }

        fn summary(&self) -> Summary {
            self.summary()
        }
    }
}
