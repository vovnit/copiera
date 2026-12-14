//! Image blobs live as files next to the database, sharded by hash prefix, so the
//! database stays small and native image loaders can read (and downsample) them directly.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::Result;

pub struct BlobDir {
    root: PathBuf,
}

impl BlobDir {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn image_path(&self, hash: &str) -> PathBuf {
        self.shard(hash).join(format!("{hash}.png"))
    }

    pub fn thumbnail_path(&self, hash: &str) -> PathBuf {
        self.shard(hash).join(format!("{hash}.thumb.png"))
    }

    fn shard(&self, hash: &str) -> PathBuf {
        self.root.join(hash.get(..2).unwrap_or("00"))
    }

    pub fn exists(&self, hash: &str) -> bool {
        self.image_path(hash).exists()
    }

    pub fn write(&self, hash: &str, png: &[u8], thumbnail: Option<&[u8]>) -> Result<()> {
        if !self.exists(hash) {
            write_atomic(&self.image_path(hash), png)?;
        }
        if let Some(t) = thumbnail {
            write_atomic(&self.thumbnail_path(hash), t)?;
        }
        Ok(())
    }

    pub fn read(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.image_path(hash))?)
    }

    pub fn remove(&self, hash: &str) {
        let _ = fs::remove_file(self.image_path(hash));
        let _ = fs::remove_file(self.thumbnail_path(hash));
    }

    /// All image hashes present on disk (for orphan sweeping).
    pub fn list(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for shard in fs::read_dir(&self.root)?.flatten() {
            if !shard.path().is_dir() {
                continue;
            }
            for f in fs::read_dir(shard.path())?.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if let Some(hash) = name.strip_suffix(".png").filter(|h| !h.ends_with(".thumb")) {
                    out.push(hash.to_owned());
                }
            }
        }
        Ok(out)
    }
}

/// Write to a temp file then rename, so readers never observe a half-written file.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}
