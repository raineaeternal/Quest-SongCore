//! SongCore's il2cpp-free logic.
//!
//! Hashes and lengths must stay bit for bit what the original C++ returned,
//! quirks included: level IDs and cached song lengths depend on them.

pub mod audio;
pub mod cache;
pub mod color;
pub mod hash;
pub mod level;

#[cfg(test)]
mod testing {
    use std::path::PathBuf;

    /// A temporary folder of files whose content is their own name.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(test: &str, files: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!("songcore-{test}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            for file in files {
                std::fs::write(path.join(file), file).unwrap();
            }
            Folder(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
