//! `CustomBeatmapLevelsRepository` and `CustomLevelPack`, done on the game's
//! own classes. A repository's pack list lives here until
//! [`Repository::fix_backing_dictionaries`] writes it into the object.

use bs_cordl::GlobalNamespace::{BeatmapLevel, BeatmapLevelPack, BeatmapLevelsRepository, PackBuyOption, PlayerSensitivityFlag};
use bs_cordl::System::Collections::Generic::List_1;
use bs_cordl::UnityEngine::Sprite;
use quest_hook::libil2cpp::{Gc, Il2CppArray, Il2CppString, SafePtr};
use songcore_il2cpp::log_warn;

use crate::util::{elements, read_or_empty, store, string};

pub struct Repository {
    pub object: SafePtr<BeatmapLevelsRepository>,
    packs: Vec<SafePtr<BeatmapLevelPack>>,
}

fn same_id(a: Gc<Il2CppString>, b: Gc<Il2CppString>) -> bool {
    match (a.as_ref(), b.as_ref()) {
        (Some(a), Some(b)) => a.as_utf16() == b.as_utf16(),
        (None, None) => true,
        _ => false,
    }
}

fn pack_id(pack: &SafePtr<BeatmapLevelPack>) -> Gc<Il2CppString> {
    pack.packID
}

impl Repository {
    /// An empty repository.
    pub fn new() -> Option<Self> {
        let list = List_1::<Gc<BeatmapLevelPack>>::New_0().ok()?;
        let object = BeatmapLevelsRepository::New(crate::types::reinterpret(list)).ok()?;
        (!object.is_null()).then(|| Self {
            object: SafePtr::new(object),
            packs: Vec::new(),
        })
    }

    /// Wraps a game repository, starting from its packs.
    pub fn wrap(object: Gc<BeatmapLevelsRepository>) -> Option<Self> {
        let repository = object.as_ref()?;
        let packs = elements(repository._beatmapLevelPacks)
            .into_iter()
            .filter(|pack| !pack.is_null())
            .map(SafePtr::new)
            .collect();
        Some(Self {
            object: SafePtr::new(object),
            packs,
        })
    }

    pub fn packs(&self) -> Vec<Gc<BeatmapLevelPack>> {
        self.packs.iter().map(SafePtr::as_weak).collect()
    }

    pub fn add_level_pack(&mut self, pack: Gc<BeatmapLevelPack>) {
        let Some(new) = pack.as_ref() else {
            return;
        };
        if self.packs.iter().any(|existing| same_id(pack_id(existing), new.packID)) {
            log_warn(&format!(
                "A pack with id {} was already added, not adding again!",
                read_or_empty(new.packID)
            ));
            return;
        }
        self.packs.push(SafePtr::new(pack));
    }

    pub fn remove_level_pack(&mut self, pack: Gc<BeatmapLevelPack>) {
        let Some(old) = pack.as_ref() else {
            return;
        };
        match self.packs.iter().position(|existing| same_id(pack_id(existing), old.packID)) {
            Some(index) => {
                self.packs.remove(index);
            }
            None => log_warn(&format!(
                "A pack with id {} was not added, not removing!",
                read_or_empty(old.packID)
            )),
        }
    }

    fn clear_dictionaries(repository: &mut BeatmapLevelsRepository) {
        if let Some(map) = repository._idToBeatmapLevelPack.as_mut() {
            let _ = map.Clear();
        }
        if let Some(map) = repository._beatmapLevelIdToBeatmapLevelPackId.as_mut() {
            let _ = map.Clear();
        }
        if let Some(map) = repository._idToBeatmapLevel.as_mut() {
            let _ = map.Clear();
        }
    }

    pub fn clear_level_packs(&mut self) {
        self.packs.clear();
        let mut object = self.object.as_weak();
        if let Some(repository) = object.as_mut() {
            Self::clear_dictionaries(repository);
        }
    }

    pub fn fix_backing_dictionaries(&mut self) {
        let mut object = self.object.as_weak();
        let Some(repository) = object.as_mut() else {
            return;
        };
        store(&mut repository._beatmapLevelPacks, Il2CppArray::new(self.packs()));
        Self::clear_dictionaries(repository);

        for pack in &self.packs {
            let pack_id = pack.packID;
            if let Some(map) = repository._idToBeatmapLevelPack.as_mut() {
                let _ = map.TryAdd(pack_id, pack.as_weak());
            }
            for level in elements(pack._beatmapLevels) {
                let Some(level_ref) = level.as_ref() else { continue };
                let level_id = level_ref.levelID;
                if let Some(map) = repository._beatmapLevelIdToBeatmapLevelPackId.as_mut() {
                    let _ = map.TryAdd(level_id, pack_id);
                }
                if let Some(map) = repository._idToBeatmapLevel.as_mut() {
                    let _ = map.TryAdd(level_id, level);
                }
            }
        }
    }
}

/// `CustomLevelPack::New`.
pub fn new_pack(pack_id: &str, pack_name: &str, cover: Gc<Sprite>) -> Option<SafePtr<BeatmapLevelPack>> {
    let name = string(pack_name);
    let pack = BeatmapLevelPack::New(
        string(pack_id),
        name,
        name,
        cover,
        cover,
        PackBuyOption::DisableBuyOption,
        Il2CppArray::new(std::iter::empty()),
        PlayerSensitivityFlag::Unknown,
        false,
    )
    .ok()?;
    (!pack.is_null()).then(|| SafePtr::new(pack))
}

/// `CustomLevelPack::SetLevels`.
pub fn set_levels(pack: &mut BeatmapLevelPack, levels: &[Gc<BeatmapLevel>]) {
    store(&mut pack._beatmapLevels, Il2CppArray::new(levels.iter().copied()));
    let Ok(mut all) = List_1::<Gc<BeatmapLevel>>::New_0() else {
        return;
    };
    if let Some(list) = all.as_mut() {
        let _ = list.AddRange(crate::types::reinterpret(pack._beatmapLevels));
        if !pack._additionalBeatmapLevels.is_null() {
            let _ = list.AddRange(crate::types::reinterpret(pack._additionalBeatmapLevels));
        }
    }
    store(&mut pack._allBeatmapLevels, all);
}

/// `CustomLevelPack::SortLevels`: a stable sort of `_beatmapLevels` alone, by
/// UTF-16 song name.
pub fn sort_levels(pack: &mut BeatmapLevelPack) {
    let Some(levels) = pack._beatmapLevels.as_mut() else {
        return;
    };
    let name = |level: &Gc<BeatmapLevel>| -> Vec<u16> {
        level
            .as_ref()
            .and_then(|level| level.songName.as_ref())
            .map(|name| name.as_utf16().to_vec())
            .unwrap_or_default()
    };
    let mut sorted: Vec<Gc<BeatmapLevel>> = levels.as_slice().to_vec();
    sorted.sort_by_cached_key(name);
    for (index, level) in sorted.into_iter().enumerate() {
        levels.set(index, level);
    }
}
